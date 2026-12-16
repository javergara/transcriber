//! Finding a podcast's episode to transcribe.
use crate::i18n::{fill, tr};
use crate::transcript::clock;
use crate::ui::{sidebar, theme};
use crate::workspace::{Start, Workspace};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, WindowExt};
use gpui_kit::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use transcriber_engine::podcasts::{self, Episode, Podcast};

/// An episode on its way.
pub struct Fetch {
    title: String,
    got: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    cancelled: Arc<AtomicBool>,
}

impl Fetch {
    /// How the download goes.
    pub fn progress(&self, cx: &App) -> AnyElement {
        let cancelled = self.cancelled.clone();
        let name = fill(tr("Descargando «{}»", "Downloading “{}”"), &self.title);
        sidebar::progress(
            &name,
            self.got.load(Relaxed),
            self.total.load(Relaxed),
            move || cancelled.store(true, Relaxed),
            cx,
        )
    }
}

struct Finder {
    app: Entity<Workspace>,
    query: Entity<InputState>,
    found: Vec<Podcast>,
    /// The podcast opened, with its episodes.
    open: Option<(String, Vec<Episode>)>,
    note: SharedString,
    busy: bool,
    _typed: Subscription,
}

enum Answer {
    Podcasts(Vec<Podcast>),
    Episodes(String, Vec<Episode>),
}

impl Finder {
    fn ask(&mut self, cx: &mut Context<Self>, question: impl FnOnce() -> anyhow::Result<Answer> + Send + 'static) {
        (self.busy, self.note) = (true, tr("Buscando…", "Searching…").into());
        let work = cx.background_spawn(async move { question() });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                (this.busy, this.note) = (false, "".into());
                match answer {
                    Ok(Answer::Podcasts(p)) => {
                        if p.is_empty() {
                            this.note = tr("No se encontró nada.", "Nothing was found.").into();
                        }
                        (this.found, this.open) = (p, None);
                    }
                    Ok(Answer::Episodes(name, episodes)) => this.open = Some((name, episodes)),
                    Err(e) => this.note = format!("{e:#}").into(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let text = self.query.read(cx).value().trim().to_owned();
        if text.is_empty() || self.busy {
            return;
        }
        self.ask(cx, move || {
            if podcasts::is_address(&text) {
                let (podcast, episodes) = podcasts::from_address(&text)?;
                return Ok(Answer::Episodes(podcast.name, episodes));
            }
            Ok(Answer::Podcasts(podcasts::search(&text)?))
        });
    }
}

impl Render for Finder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let faint = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let row = move |id: ElementId, title: String, about: String| {
            div()
                .id(id)
                .test_support()
                .p(theme::space(2.))
                .rounded(theme::corner(4.))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(div().truncate().child(title))
                .child(div().text_sm().text_color(faint).truncate().child(about))
        };
        let list: Vec<AnyElement> = match &self.open {
            None => self
                .found
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let podcast = p.clone();
                    row(("podcast", i).into(), p.name.clone(), p.author.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let podcast = podcast.clone();
                            this.ask(cx, move || {
                                Ok(Answer::Episodes(podcast.name.clone(), podcasts::episodes(&podcast)?))
                            });
                        }))
                        .into_any_element()
                })
                .collect(),
            Some((_, episodes)) => episodes
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let episode = e.clone();
                    let length = e.seconds.map(clock).unwrap_or_default();
                    let about = [e.date.clone(), length].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>();
                    row(("episode", i).into(), e.title.clone(), about.join(" · "))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.close_dialog(cx);
                            let (title, url) = (episode.title.clone(), episode.url.clone());
                            this.app.update(cx, |app, cx| app.fetch_episode(title, url, None, window, cx));
                        }))
                        .into_any_element()
                })
                .collect(),
        };
        div()
            .flex()
            .flex_col()
            .gap(theme::space(3.))
            .child(
                div().flex().gap(theme::space(2.)).child(div().flex_1().child(Input::new(&self.query))).child(
                    Button::new("search")
                        .primary()
                        .label(tr("Buscar", "Search"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.search(cx))),
                ),
            )
            .children(self.open.as_ref().map(|(name, _)| {
                div()
                    .flex()
                    .items_center()
                    .gap(theme::space(2.))
                    .child(div().flex_1().truncate().child(name.clone()))
                    .child(
                        Button::new("back").small().ghost().label(tr("Todos los resultados", "All results")).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.open = None;
                                cx.notify();
                            }),
                        ),
                    )
            }))
            .child(theme::note(self.note.clone(), cx))
            .child(div().id("results").max_h(px(380.)).overflow_y_scroll().children(list))
    }
}

impl Workspace {
    pub fn find_podcast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        let hint = tr(
            "Nombre de un podcast, o la dirección de un feed o episodio",
            "A podcast's name, or a feed or episode address",
        );
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        query.focus_handle(cx).focus(window, cx);
        let finder = cx.new(|cx| Finder {
            app,
            _typed: cx.subscribe(&query, |this: &mut Finder, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.search(cx);
                }
            }),
            query: query.clone(),
            found: vec![],
            open: None,
            note: "".into(),
            busy: false,
        });
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                query.focus_handle(cx).focus(window, cx);
            }
            dialog
                .title(tr("Buscar un podcast", "Find a podcast"))
                .w(px(600.))
                .on_ok(|_, _, _| false) // the return key searches: what is found is shown here
                .child(finder.clone())
        });
    }

    /// Downloads an episode and opens it, at a time if one is given.
    pub fn fetch_episode(
        &mut self,
        title: String,
        url: String,
        at: Option<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fetch.is_some() {
            return;
        }
        self.error = None;
        let (got, total) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let cancelled = Arc::new(AtomicBool::new(false));
        self.fetch =
            Some(Fetch { title: title.clone(), got: got.clone(), total: total.clone(), cancelled: cancelled.clone() });
        let (stop, from) = (cancelled.clone(), url.clone());
        let work = cx.background_spawn(async move {
            podcasts::fetch(&title, &from, |g, t| {
                got.store(g, Relaxed);
                total.store(t, Relaxed);
                !stop.load(Relaxed)
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.fetch = None;
                match result {
                    Ok(path) => {
                        this.start(Start::File { path, address: Some(url), at }, window, cx);
                    }
                    Err(_) if cancelled.load(Relaxed) => {}
                    Err(e) => this.error = Some(format!("{e:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A link asks for an episode: nothing is downloaded without a yes, since any page can open a link.
    pub fn confirm_address(&mut self, url: String, at: Option<f64>, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let (app, url) = (app.clone(), url.clone());
            dialog
                .title(tr("Un enlace quiere abrir este audio", "A link wants to open this audio"))
                .child(div().child(url.clone()))
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("cancel")
                                .label(tr("Cancelar", "Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("fetch")
                                .primary()
                                .label(tr("Descargar y transcribir", "Download and transcribe"))
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let name = url.split(['?', '#']).next().unwrap_or(&url);
                                    let name = name.rsplit('/').next().unwrap_or(name).to_owned();
                                    app.update(cx, |this, cx| this.fetch_episode(name, url.clone(), at, window, cx));
                                }),
                        ),
                )
        });
    }
}
