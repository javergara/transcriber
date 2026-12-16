//! The page's files, and the one socket everything else goes through.
use crate::live::{Live, Told};
use crate::{Session, State, Tab, lock};
use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Request, State as Shared};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use tokio::time::{MissedTickBehavior, interval, timeout};
use transcriber_audio::Resampler;
use transcriber_audio::tab::{Answer, Refusal, TabRequest};

const HELLO_WITHIN: Duration = Duration::from_secs(5);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_millis(100);

/// Nothing from anywhere else, nothing written in the page itself, and no showing it inside another page.
fn policy(port: u16) -> String {
    format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self' ws://127.0.0.1:{port}; \
         frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    )
}

/// Whether a request comes from the page itself, or from someone opening it. A socket always says where it's from.
fn is_ours(headers: &HeaderMap, socket: bool, port: u16) -> bool {
    let host = format!("127.0.0.1:{port}");
    let get = |name| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
    let from = headers.get(header::ORIGIN).is_some();
    let page = get(header::ORIGIN) == Some(&format!("http://{host}"));
    get(header::HOST) == Some(&host) && (page || !from && !socket)
}

/// Only by its own name: a page elsewhere that had its name lead here would bring that one.
async fn door(Shared(state): Shared<Arc<State>>, request: Request, next: Next) -> Response {
    let fine = is_ours(request.headers(), request.uri().path() == "/socket", state.port);
    let mut response = if fine { next.run(request).await } else { StatusCode::FORBIDDEN.into_response() };
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, policy(state.port).as_str()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        headers.insert(name, HeaderValue::from_str(value).expect("plain text"));
    }
    response
}

pub fn router(state: Arc<State>) -> Router {
    let file = |kind: &'static str, text: &'static str| {
        get(move || async move { ([(header::CONTENT_TYPE, format!("{kind}; charset=utf-8"))], text) })
    };
    Router::new()
        .route("/", file("text/html", include_str!("../assets/index.html")))
        .route("/page.js", file("text/javascript", include_str!("../assets/page.js")))
        .route("/page.css", file("text/css", include_str!("../assets/page.css")))
        // the extension's: the sound is taken from a tab in the same way
        .route("/worklet.js", file("text/javascript", include_str!("../../../extension/worklet.js")))
        .route("/socket", get(socket))
        .layer(from_fn_with_state(state.clone(), door))
        .with_state(state)
}

async fn socket(Shared(state): Shared<Arc<State>>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    let browser = browser(headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or(""));
    upgrade.max_message_size(1 << 20).on_upgrade(move |ws| async move {
        // an error is the page having gone
        let _ = talk(ws, state, browser).await;
    })
}

/// The browser's name, from what it says of itself.
fn browser(agent: &str) -> String {
    let known =
        [("Edg/", "Edge"), ("OPR/", "Opera"), ("Firefox/", "Firefox"), ("Chrome/", "Chrome"), ("Safari/", "Safari")];
    known.iter().find(|k| agent.contains(k.0)).map_or("?", |k| k.1).into()
}

/// The first thing a page says: the ticket in its address, or the session it got for one.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Hello {
    Ticket(String),
    Session(String),
}

/// What a page asks for, once it's in. Its sound comes as binary messages.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Asked {
    Start { rate: f64 },
    Stop {},
    Mute {},
}

/// A connection counted as open for as long as this lives.
struct Open(Arc<Session>);

impl Open {
    fn new(session: Arc<Session>) -> Self {
        session.open.fetch_add(1, Relaxed);
        Self(session)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Relaxed);
    }
}

/// The tab being shared by this connection.
enum Sharing {
    No,
    Asked(Answer, f64, Instant),
    Yes(Answer, std::sync::mpsc::Sender<Vec<f32>>, Box<Resampler>),
}

async fn say(ws: &mut WebSocket, what: Value) -> Result<(), axum::Error> {
    ws.send(Message::text(what.to_string())).await
}

async fn talk(mut ws: WebSocket, state: Arc<State>, browser: String) -> Result<(), axum::Error> {
    let Ok(Some(Ok(Message::Text(text)))) = timeout(HELLO_WITHIN, ws.recv()).await else { return Ok(()) };
    let entered = match serde_json::from_str(&text) {
        Ok(Hello::Ticket(t)) => state.enter(&t, browser),
        Ok(Hello::Session(key)) => state.session(&key).map(|s| (key, s)),
        Err(_) => None,
    };
    let Some((key, session)) = entered else {
        say(&mut ws, json!({ "refused": "expired", "language": state.language })).await?;
        return ws.send(Message::Close(None)).await;
    };
    let open = Open::new(session);
    let session = &open.0;
    say(&mut ws, json!({ "session": key, "language": state.language })).await?;

    let mut ticks = interval(TICK);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut sharing = Sharing::No;
    let (mut look, mut shown, mut told) = (0, None::<Arc<Live>>, Told::default());
    loop {
        tokio::select! {
            message = ws.recv() => match message {
                Some(Ok(Message::Binary(bytes))) => {
                    if let Sharing::Yes(_, to, resampler) = &mut sharing {
                        let pcm: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
                        let _ = to.send(resampler.push(&pcm)); // if it's over, the next tick says so
                    }
                }
                Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                    Ok(Asked::Start { rate }) if (8_000.0..=384_000.0).contains(&rate) => {
                        let (request, answer) = TabRequest::new(String::new()); // the browser doesn't say the title
                        if state.tabs.send(Tab { request, session: session.clone() }).is_err() {
                            return Ok(());
                        }
                        sharing = Sharing::Asked(answer, rate, Instant::now());
                    }
                    Ok(Asked::Mute {}) => {
                        if let Some(live) = lock(&session.live).as_ref() {
                            live.mute();
                        }
                    }
                    Ok(Asked::Stop {}) => sharing = Sharing::No, // the transcript ends with its sound
                    _ => return Ok(()),
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Ok(()),
                Some(Ok(_)) => {}
            },
            _ = ticks.tick() => {
                if state.session(&key).is_none() {
                    say(&mut ws, json!({ "refused": "closed", "language": state.language })).await?;
                    return ws.send(Message::Close(None)).await;
                }
                sharing = match sharing {
                    Sharing::Asked(answer, rate, since) => match answer.now() {
                        Some(Ok(to)) => {
                            say(&mut ws, json!({ "sharing": true })).await?;
                            Sharing::Yes(answer, to, Box::new(Resampler::new(rate)))
                        }
                        None if since.elapsed() < ANSWER_WITHIN => Sharing::Asked(answer, rate, since),
                        why => {
                            let models = matches!(why, Some(Err(Refusal::Models)));
                            say(&mut ws, json!({ "sharing": false, "why": if models { "models" } else { "busy" } })).await?;
                            Sharing::No
                        }
                    },
                    Sharing::Yes(answer, ..) if answer.is_over() => {
                        say(&mut ws, json!({ "sharing": false })).await?; // stopped in the app
                        Sharing::No
                    }
                    other => other,
                };
                let now = { let l = lock(&state.look); (l.0 != look).then(|| l.clone()) };
                if let Some((n, colours)) = now {
                    look = n;
                    say(&mut ws, json!({ "look": colours })).await?;
                }
                let live = lock(&session.live).clone();
                let Some(live) = live else { continue };
                if !shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &live)) {
                    (shown, told) = (Some(live.clone()), Told::default());
                    say(&mut ws, json!({ "new": true })).await?;
                }
                if let Some(s) = told.state(&live) {
                    say(&mut ws, json!({ "state": s })).await?;
                }
                if let Some(words) = told.words(&live) {
                    say(&mut ws, json!({ "words": words })).await?;
                }
                if let Some((time, level)) = told.level(&live) {
                    say(&mut ws, json!({ "time": time, "level": level })).await?;
                }
            }
        }
    }
}
