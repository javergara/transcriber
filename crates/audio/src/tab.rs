//! One Chrome tab's sound, sent by the extension in `extension/` over a WebSocket on this Mac.
//!
//! Only the extension may connect: browsers state the origin of a connection truthfully, so no web page can pass for
//! it, and the pairing code keeps out other programs on this Mac.
use crate::Resampler;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, atomic::AtomicBool, atomic::Ordering::Relaxed};
use std::time::Duration;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::{Message, WebSocket};

pub const PORT: u16 = 47813;
pub const ORIGIN: &str = "chrome-extension://nnamfjjdolaghgjdbmbefffeaiemgkem";
const HELLO_WITHIN: Duration = Duration::from_secs(5);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// Why a tab is turned down, in the words the extension knows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refusal {
    Busy,
    Models,
}

/// A tab that asks to be transcribed. Dropping it turns it down.
pub struct TabRequest {
    pub title: String,
    answer: SyncSender<Result<Sender<Vec<f32>>, Refusal>>,
    stop: Arc<AtomicBool>,
}

/// Disconnects the tab when dropped.
pub struct TabCapture(Arc<AtomicBool>);

impl Drop for TabCapture {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

/// What the app will say to a request, for whoever brings the tab's sound.
pub struct Answer {
    said: Receiver<Result<Sender<Vec<f32>>, Refusal>>,
    stop: Arc<AtomicBool>,
}

impl Answer {
    /// Where to send the sound, at 16 kHz, or why not; `None` while there's no answer.
    pub fn now(&self) -> Option<Result<Sender<Vec<f32>>, Refusal>> {
        match self.said.try_recv() {
            Ok(said) => Some(said),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Refusal::Busy)),
        }
    }

    /// The app no longer wants the sound.
    pub fn is_over(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

impl TabRequest {
    pub fn new(title: String) -> (Self, Answer) {
        let (answer, said) = sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        (Self { title, answer, stop: stop.clone() }, Answer { said, stop })
    }

    /// Starts receiving the tab's audio. It ends when the tab closes, or when the capture is dropped.
    pub fn accept(self) -> (TabCapture, Receiver<Vec<f32>>) {
        let (to, audio) = channel();
        let _ = self.answer.send(Ok(to));
        (TabCapture(self.stop), audio)
    }

    pub fn refuse(self, why: Refusal) {
        let _ = self.answer.send(Err(why));
    }
}

#[derive(Deserialize)]
struct Hello {
    code: String,
    #[serde(default)]
    title: String,
    rate: f64,
}

/// Waits for tabs for as long as the app runs.
pub fn serve(code: String) -> Result<Receiver<TabRequest>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).context("another Transcriber may be open")?;
    serve_on(listener, code)
}

fn serve_on(listener: TcpListener, code: String) -> Result<Receiver<TabRequest>> {
    let (to, requests) = channel();
    std::thread::Builder::new().name("tabs".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let (to, code) = (to.clone(), code.clone());
            std::thread::spawn(move || {
                if let Err(e) = talk(stream, &code, &to) {
                    eprintln!("tab: {e:#}");
                }
            });
        }
    })?;
    Ok(requests)
}

#[allow(clippy::result_large_err)] // the type that tungstenite asks for
fn only_the_extension(request: &Request, response: Response) -> Result<Response, ErrorResponse> {
    if request.headers().get("origin").is_some_and(|o| o == ORIGIN) {
        return Ok(response);
    }
    let mut no = ErrorResponse::new(None);
    *no.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
    Err(no)
}

fn refuse(mut ws: WebSocket<TcpStream>, why: &str) -> Result<()> {
    ws.send(Message::text(format!(r#"{{"error":"{why}"}}"#)))?;
    ws.close(None)?;
    // let the message through before the socket goes
    while ws.read().is_ok() {}
    Ok(())
}

fn talk(stream: TcpStream, code: &str, requests: &Sender<TabRequest>) -> Result<()> {
    stream.set_read_timeout(Some(HELLO_WITHIN))?;
    let mut ws = tungstenite::accept_hdr(stream, only_the_extension).map_err(|e| anyhow::anyhow!("{e}"))?;
    let hello: Hello = serde_json::from_str(ws.read()?.to_text()?)?;
    if hello.code != code {
        std::thread::sleep(Duration::from_secs(1)); // slows down guessing
        return refuse(ws, "code");
    }
    anyhow::ensure!((8_000.0..=384_000.0).contains(&hello.rate), "odd sample rate {}", hello.rate);
    let (request, answer) = TabRequest::new(hello.title);
    requests.send(request)?;
    let audio = match answer.said.recv_timeout(ANSWER_WITHIN) {
        Ok(Ok(audio)) => audio,
        Ok(Err(Refusal::Models)) => return refuse(ws, "models"),
        _ => return refuse(ws, "busy"),
    };
    ws.send(Message::text("{}"))?;
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut resampler = Resampler::new(hello.rate);
    while !answer.is_over() {
        match ws.read() {
            Ok(Message::Binary(bytes)) => {
                let pcm: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
                if audio.send(resampler.push(&pcm)).is_err() {
                    break;
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return Ok(()), // the tab or Chrome went away
        }
    }
    ws.close(None)?;
    while ws.read().is_ok() {}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tungstenite::client::IntoClientRequest;

    type Client = WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

    fn server() -> (String, Receiver<TabRequest>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        (url, serve_on(listener, "12345678".into()).unwrap())
    }

    fn connect(url: &str, origin: &str) -> Result<Client, tungstenite::Error> {
        let mut request = url.into_client_request().unwrap();
        request.headers_mut().insert("origin", origin.parse().unwrap());
        Ok(tungstenite::connect(request)?.0)
    }

    fn hello(ws: &mut Client, code: &str) {
        ws.send(Message::text(format!(r#"{{"code":"{code}","title":"Radio","rate":48000}}"#))).unwrap();
    }

    #[test]
    fn web_pages_are_kept_out() {
        let (url, _requests) = server();
        assert!(connect(&url, "https://example.com").is_err());
        assert!(connect(&url, "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").is_err());
    }

    #[test]
    fn a_wrong_code_is_refused() {
        let (url, requests) = server();
        let mut ws = connect(&url, ORIGIN).unwrap();
        hello(&mut ws, "00000000");
        assert_eq!(ws.read().unwrap().to_text().unwrap(), r#"{"error":"code"}"#);
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn a_tab_is_heard_until_either_side_stops() {
        let (url, requests) = server();
        for app_stops in [true, false] {
            let mut ws = connect(&url, ORIGIN).unwrap();
            hello(&mut ws, "12345678");
            let request = requests.recv().unwrap();
            assert_eq!(request.title, "Radio");
            let (capture, audio) = request.accept();
            assert_eq!(ws.read().unwrap().to_text().unwrap(), "{}");
            let second: Vec<u8> = (0..48_000).flat_map(|_| 0.5f32.to_le_bytes()).collect();
            ws.send(Message::binary(second)).unwrap();
            let heard = audio.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!((15_900..=16_000).contains(&heard.len()) && (heard[8000] - 0.5).abs() < 0.01);
            if app_stops {
                drop(capture);
                assert!(matches!(ws.read(), Ok(Message::Close(_))));
            } else {
                ws.close(None).unwrap();
                assert!(audio.recv_timeout(Duration::from_secs(5)).is_err());
            }
        }
    }

    #[test]
    fn the_app_can_turn_a_tab_down() {
        let (url, requests) = server();
        let mut ws = connect(&url, ORIGIN).unwrap();
        hello(&mut ws, "12345678");
        requests.recv().unwrap().refuse(Refusal::Models);
        assert_eq!(ws.read().unwrap().to_text().unwrap(), r#"{"error":"models"}"#);
    }
}
