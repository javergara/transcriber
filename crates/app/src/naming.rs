//! Names for transcripts from what was said in them, with the language model that macOS has.
use crate::document::Document;
use crate::i18n::tr;
use crate::settings;
use crate::transcript;
use crate::workspace::Workspace;
use gpui_kit::*;
use std::sync::Arc;
use transcriber_core::export;
use transcriber_core::title::{Failure, clean, excerpt, is_enough, shrinking};
use transcriber_engine::history::{self, Contents, Entry, Named};
use transcriber_engine::session::Transcript;
use transcriber_translate::title::{self, Status};

/// How many characters of a transcript are read at first: an idea of the whole, without taking long.
const READ: usize = 8000;

type Can = dyn Fn(Option<&str>) -> Status + Send + Sync;
type Suggest = dyn Fn(&str, &str) -> Result<String, Failure> + Send + Sync;

/// Where names come from.
#[derive(Clone)]
pub struct Naming {
    /// Whether there can be names, in a language or at all.
    pub status: Arc<Can>,
    /// What the model answers for a text in a language.
    pub suggest: Arc<Suggest>,
}

impl Global for Naming {}

impl Default for Naming {
    fn default() -> Self {
        if cfg!(test) {
            // tests say what it answers
            return Self { status: Arc::new(|_| Status::Unsupported), suggest: Arc::new(|_, _| Err(Failure::TooLong)) };
        }
        Self { status: Arc::new(title::status), suggest: Arc::new(title::suggest) }
    }
}

enum Outcome {
    Title(String),
    /// Too little was said, or about nothing in particular.
    Nothing,
    Not(Status),
    Failed(String),
}

/// Why there are no names, for the user.
pub fn why(status: Status) -> Option<&'static str> {
    Some(match status {
        Status::Ready => return None,
        Status::Off => tr(
            "Para sugerir nombres hace falta Apple Intelligence. Actívalo en Ajustes del Sistema › Apple Intelligence y Siri.",
            "Suggesting names needs Apple Intelligence. Turn it on in System Settings › Apple Intelligence & Siri.",
        ),
        Status::Downloading => tr(
            "macOS todavía está descargando el modelo que sugiere los nombres. Prueba más tarde.",
            "macOS is still downloading the model that suggests names. Try later.",
        ),
        Status::Unsupported => tr(
            "Esta Mac no tiene Apple Intelligence, que es lo que sugiere los nombres.",
            "This Mac doesn't have Apple Intelligence, which is what suggests names.",
        ),
        Status::Language => tr(
            "Apple Intelligence no sugiere nombres en el idioma de esta transcripción.",
            "Apple Intelligence doesn't suggest names in this transcript's language.",
        ),
    })
}

impl Naming {
    /// `told`: the language chosen, for when it wasn't heard.
    fn name(&self, contents: Contents, told: Option<&str>) -> Outcome {
        let t = Transcript { segments: contents.segments, speakers: contents.speakers, ..Default::default() };
        let said = export::text(&t.segments, |s| t.speakers.person(s), |s| transcript::name(&t, s));
        if !is_enough(&said) {
            return Outcome::Nothing;
        }
        let Some(language) = t.segments.iter().find_map(|s| s.language.as_deref()).or(told) else {
            return Outcome::Not(Status::Language);
        };
        match (self.status)(Some(language)) {
            Status::Ready => {}
            other => return Outcome::Not(other),
        }
        match shrinking(READ, |limit| (self.suggest)(language, &excerpt(&said, limit))) {
            Ok(answer) => clean(&answer, &said).map_or(Outcome::Nothing, Outcome::Title),
            Err(e) => Outcome::Failed(e),
        }
    }
}

impl Workspace {
    /// Names a transcript from what was said. Unless the user asked for it, only one that the app had named, and without
    /// a word if it can't.
    pub fn suggest_name(&mut self, id: &str, open: Option<&Entity<Document>>, asked: bool, cx: &mut Context<Self>) {
        if self.thinking.iter().any(|t| t == id) {
            return;
        }
        let open = open.cloned().or_else(|| self.open_document(id, cx));
        let (entry, contents) = match &open {
            Some(document) => {
                let d = document.read(cx);
                let t = d.shared.read();
                (d.entry.clone(), Some(Contents { segments: t.segments.clone(), speakers: t.speakers.clone() }))
            }
            None => match history::find(id) {
                Some(entry) => (entry, None),
                None => return,
            },
        };
        let told = settings::get(cx).options.language.clone();
        let naming = cx.default_global::<Naming>().clone();
        let (id, old) = (id.to_owned(), entry.name.clone());
        self.thinking.push(id.clone());
        let work =
            cx.background_spawn(async move { naming.name(contents.unwrap_or_else(|| entry.load()), told.as_deref()) });
        cx.spawn(async move |this, cx| {
            let outcome = work.await;
            let _ = this.update(cx, |this, cx| {
                this.thinking.retain(|t| *t != id);
                let problem = match outcome {
                    Outcome::Title(title) => {
                        let still = |e: &Entry| e.name == old && (asked || e.named == Named::App);
                        this.give_name(&id, &title, still, cx);
                        None
                    }
                    Outcome::Nothing => Some(
                        tr(
                            "Se dijo muy poco, o de nada en concreto, para sugerir un nombre.",
                            "Too little was said, or about nothing in particular, to suggest a name.",
                        )
                        .to_owned(),
                    ),
                    Outcome::Not(status) => why(status).map(Into::into),
                    Outcome::Failed(e) => {
                        Some(format!("{}: {e}", tr("No se pudo sugerir un nombre", "Couldn't suggest a name")))
                    }
                };
                if let Some(problem) = problem.filter(|_| asked) {
                    this.error = Some(problem.into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Gives a suggested name, if it's still wanted: the user may have written one, be writing it, or have deleted all of it.
    fn give_name(&mut self, id: &str, title: &str, still: impl Fn(&Entry) -> bool, cx: &mut Context<Self>) {
        if self.renaming.as_ref().is_some_and(|r| r.0 == id) {
            return;
        }
        self.change_entry(id, cx, |e, writing| {
            if !writing && still(e) {
                e.suggest(title);
            }
        });
    }

    /// Goes back to the name it had before one was suggested.
    pub fn take_back(&mut self, id: &str, cx: &mut Context<Self>) {
        self.change_entry(id, cx, |e, _| e.take_back());
    }

    /// Changes an entry where it is: in its open document, which has the latest, or in the library. Tells whether its
    /// title is being written.
    fn change_entry(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Entry, bool)) {
        match self.open_document(id, cx) {
            Some(document) => document.update(cx, |d, cx| {
                let writing = d.titling.is_some();
                f(&mut d.entry, writing);
                d.keep(cx);
                cx.notify();
            }),
            None => {
                if let Err(e) = history::change(id, |e| f(e, false)) {
                    self.error = Some(format!("{e:#}").into());
                }
                self.look_up(cx);
            }
        }
    }
}
