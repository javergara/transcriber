//! Translating the transcript, sentence by sentence as it comes, with the languages macOS has.
use crate::document::Document;
use crate::i18n::{fill, tr};
use crate::settings;
use crate::ui::home::choice;
use crate::ui::theme::{self, icon};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::{ActiveTheme, Sizable};
use gpui_kit::*;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use transcriber_core::{export::paragraphs, language, layout::sentences};
use transcriber_translate::{self as translate, Status};

/// A few sentences at a time: macOS takes about a quarter of a second for each.
const BATCH: usize = 6;
/// What macOS translates to.
const TARGETS: [&str; 24] = [
    "ar", "zh", "ko", "da", "es", "fi", "fr", "he", "hi", "nl", "en", "id", "it", "ja", "ms", "no", "pl", "pt", "de",
    "ru", "sv", "th", "tr", "uk",
];
const LOOK_AGAIN: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Translation {
    /// Sentences translated (or `None` for those that can't be).
    pub done: HashMap<String, Option<String>>,
    /// Goes up with each change.
    pub version: u64,
    busy: bool,
    /// Languages that macOS has to download first, and when that was last checked.
    missing: Option<(String, String, Instant)>,
    note: Option<SharedString>,
}

enum Outcome {
    Translated(Vec<String>),
    Download,
    Unsupported,
    Failed(String),
}

impl Document {
    fn set_translation(&mut self, to: Option<&'static str>, cx: &mut Context<Self>) {
        settings::change(cx, |s| s.translate_to = to.map(Into::into));
        self.translation = Translation { version: self.translation.version + 1, ..Default::default() };
        self.translate(cx);
    }

    /// Looks again, while macOS downloads a language.
    pub fn keep_translating(&mut self, cx: &mut Context<Self>) {
        if self.translation.missing.as_ref().is_some_and(|m| m.2.elapsed() > LOOK_AGAIN) {
            self.translation.missing = None;
            self.translate(cx);
        }
    }

    /// Translates the next sentences that need it, one batch at a time.
    pub fn translate(&mut self, cx: &mut Context<Self>) {
        let Some(to) = settings::get(cx).translate_to.clone() else { return };
        if self.translation.busy || self.translation.missing.is_some() {
            return;
        }
        let told = settings::get(cx).options.language.clone().filter(|_| self.is_running());
        let (mut from, mut batch): (Option<String>, Vec<String>) = (None, vec![]);
        {
            let t = self.shared.read();
            for p in paragraphs(&t.segments, |s| t.speakers.person(s)) {
                let at = t.segments.partition_point(|s| s.start <= p.words[0].start + 0.01).max(1) - 1;
                let Some(heard) = t.segments[at].language.clone().or_else(|| told.clone()) else {
                    continue; // too little said to tell
                };
                if heard == to || from.as_ref().is_some_and(|f| *f != heard) {
                    continue;
                }
                let new = sentences(&p.words).into_iter().filter(|s| !self.translation.done.contains_key(s));
                batch.extend(new);
                if !batch.is_empty() {
                    from = Some(heard);
                }
                if batch.len() >= BATCH {
                    batch.truncate(BATCH);
                    break;
                }
            }
        }
        let Some(from) = from else { return };
        self.translation.busy = true;
        let (source, target, texts) = (from.clone(), to.clone(), batch.clone());
        let work = cx.background_spawn(async move {
            match translate::status(&source, &target) {
                Status::Available => Outcome::Download,
                Status::Unsupported => Outcome::Unsupported,
                Status::Installed => match translate::translate(&source, &target, &texts) {
                    Ok(out) => Outcome::Translated(out),
                    Err(e) => Outcome::Failed(e.to_string()),
                },
            }
        });
        cx.spawn(async move |this, cx| {
            let outcome = work.await;
            let _ = this.update(cx, |this, cx| {
                if settings::get(cx).translate_to.as_ref() != Some(&to) {
                    return; // another language was chosen meanwhile
                }
                let t = &mut this.translation;
                (t.busy, t.note) = (false, None);
                t.version += 1;
                let name = language::name(&from).unwrap_or(&from);
                match outcome {
                    Outcome::Translated(out) => t.done.extend(batch.into_iter().zip(out.into_iter().map(Some))),
                    Outcome::Download => t.missing = Some((from, to, Instant::now())),
                    Outcome::Unsupported => {
                        t.note =
                            Some(fill(tr("macOS no traduce desde {}", "macOS can't translate from {}"), name).into());
                        t.done.extend(batch.into_iter().map(|s| (s, None)));
                    }
                    Outcome::Failed(e) => {
                        t.note = Some(e.into());
                        t.done.extend(batch.into_iter().map(|s| (s, None)));
                    }
                }
                this.translate(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn translation_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let app = cx.entity();
        let chosen = settings::get(cx).translate_to.clone();
        let off = tr("Sin traducir", "No translation");
        let label = match chosen.as_deref().and_then(language::name) {
            Some(name) => name.to_owned(),
            None => tr("Traducir", "Translate").into(),
        };
        let menu = Button::new("translate")
            .small()
            .ghost()
            .icon(icon("languages"))
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                let none = app.clone();
                let menu = choice(menu.scrollable(true).max_h(px(380.)), off, chosen.is_none(), move |_, cx| {
                    none.update(cx, |this, cx| this.set_translation(None, cx));
                });
                TARGETS.iter().fold(menu, |menu, &code| {
                    let app = app.clone();
                    let name = language::name(code).unwrap_or(code);
                    choice(menu, name, chosen.as_deref() == Some(code), move |_, cx| {
                        app.update(cx, |this, cx| this.set_translation(Some(code), cx));
                    })
                })
            });
        let missing = self.translation.missing.as_ref().map(|(from, to, _)| {
            let (from, to) = (from.clone(), to.clone());
            Button::new("get-language")
                .small()
                .outline()
                .label(tr("Descargar el idioma", "Download the language"))
                .on_click(move |_, _, _| translate::download(&from, &to))
        });
        div().flex().items_center().gap(theme::space(2.)).child(menu).children(missing).children(
            self.translation.note.clone().map(|n| div().text_sm().text_color(cx.theme().muted_foreground).child(n)),
        )
    }
}
