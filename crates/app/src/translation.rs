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
use transcriber_core::{export::paragraphs, language, layout::sentences, types::Segment};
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

/// The next sentences to translate, and the language they're in: all in the same one.
fn next(
    segments: &[Segment],
    person: impl Fn(usize) -> usize,
    to: &str,
    told: Option<&str>,
    done: impl Fn(&String) -> bool,
) -> Option<(String, Vec<String>)> {
    let (mut from, mut batch): (Option<String>, Vec<String>) = (None, vec![]);
    for p in paragraphs(segments, person) {
        let at = segments.partition_point(|s| s.start <= p.words[0].start + 0.01).max(1) - 1;
        let Some(heard) = segments[at].language.as_deref().or(told) else {
            continue; // too little said to tell
        };
        if heard == to || from.as_ref().is_some_and(|f| f != heard) {
            continue;
        }
        batch.extend(sentences(&p.words).into_iter().filter(|s| !done(s)));
        if !batch.is_empty() {
            from = Some(heard.to_owned());
        }
        if batch.len() >= BATCH {
            batch.truncate(BATCH);
            break;
        }
    }
    Some((from?, batch))
}

impl Translation {
    /// Takes in how a batch went.
    fn settle(&mut self, outcome: Outcome, from: String, to: String, batch: Vec<String>) {
        (self.busy, self.note) = (false, None);
        self.version += 1;
        let name = language::name(&from).unwrap_or(&from);
        match outcome {
            Outcome::Translated(out) => self.done.extend(batch.into_iter().zip(out.into_iter().map(Some))),
            Outcome::Unsupported => {
                self.note = Some(fill(tr("macOS no traduce desde {}", "macOS can't translate from {}"), name).into());
                self.done.extend(batch.into_iter().map(|s| (s, None)));
            }
            Outcome::Failed(e) => {
                self.note = Some(e.into());
                self.done.extend(batch.into_iter().map(|s| (s, None)));
            }
            Outcome::Download => self.missing = Some((from, to, Instant::now())),
        }
    }
}

impl Document {
    pub(crate) fn set_translation(&mut self, to: Option<&'static str>, cx: &mut Context<Self>) {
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
        let next = {
            let t = self.shared.read();
            let done = |s: &String| self.translation.done.contains_key(s);
            next(&t.segments, |s| t.speakers.person(s), &to, told.as_deref(), done)
        };
        let Some((from, batch)) = next else { return };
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
                this.translation.settle(outcome, from, to, batch);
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

#[cfg(test)]
mod tests {
    use super::{BATCH, Outcome, Translation, next};
    use transcriber_core::types::{Segment, Word};

    /// What one person says, in a language: a word each half a second.
    fn said(text: &str, start: f64, speaker: usize, language: Option<&str>) -> Segment {
        let at = |i: usize| start + i as f64 * 0.5;
        let words: Vec<Word> = text
            .split(' ')
            .enumerate()
            .map(|(i, w)| Word { speaker: Some(speaker), ..Word::new(w, at(i), at(i) + 0.4) })
            .collect();
        let end = words.last().unwrap().end;
        Segment { start, end, text: text.into(), words, language: language.map(Into::into) }
    }

    fn wanted(segments: &[Segment], to: &str, told: Option<&str>, done: &[&str]) -> Option<(String, Vec<String>)> {
        next(segments, |s| s, to, told, |s| done.contains(&s.as_str()))
    }

    #[test]
    fn only_what_is_in_another_language_and_isnt_done_is_translated() {
        let all = [
            said("Hello everyone.", 0.0, 0, Some("en")),
            said("Hola a todos.", 5.0, 1, Some("es")),
            said("Good morning.", 10.0, 0, Some("en")),
            said("Bonjour à tous.", 15.0, 1, Some("fr")),
        ];
        let batch = |from: &str, s: &[&str]| Some((from.to_owned(), s.iter().map(|s| (*s).to_owned()).collect()));
        assert_eq!(wanted(&all, "es", None, &[]), batch("en", &["Hello everyone.", "Good morning."]));
        assert_eq!(wanted(&all, "es", None, &["Hello everyone."]), batch("en", &["Good morning."]));
        // one language at a time: the next waits for its turn
        let english = ["Hello everyone.", "Good morning."];
        assert_eq!(wanted(&all, "es", None, &english), batch("fr", &["Bonjour à tous."]));
        assert_eq!(wanted(&all, "es", None, &[english[0], english[1], "Bonjour à tous."]), None);
    }

    #[test]
    fn a_language_not_known_is_the_one_chosen_or_waits() {
        let all = [said("Hello everyone.", 0.0, 0, None)];
        assert_eq!(wanted(&all, "es", None, &[]), None);
        assert_eq!(wanted(&all, "es", Some("en"), &[]).unwrap().0, "en");
    }

    #[test]
    fn it_goes_a_few_sentences_at_a_time() {
        let all: Vec<_> = (0..20).map(|i| said(&format!("Number {i}."), f64::from(i) * 5.0, 0, Some("en"))).collect();
        assert_eq!(wanted(&all, "es", None, &[]).unwrap().1.len(), BATCH);
        // also when someone says them all in one go
        let many: Vec<String> = (0..20).map(|i| format!("Number {i}.")).collect();
        let all = [said(&many.join(" "), 0.0, 0, Some("en"))];
        assert_eq!(wanted(&all, "es", None, &[]).unwrap().1, many[..BATCH]);
    }

    #[test]
    fn what_comes_back_is_kept_and_what_cant_be_isnt_tried_again() {
        let batch = || vec!["One.".to_owned(), "Two.".to_owned()];
        let settled = |outcome| {
            let mut t = Translation { busy: true, ..Default::default() };
            t.settle(outcome, "el".into(), "es".into(), batch());
            assert!(!t.busy && t.version == 1);
            t
        };
        let t = settled(Outcome::Translated(vec!["Uno.".into(), "Dos.".into()]));
        assert_eq!((t.done["One."].as_deref(), t.done["Two."].as_deref()), (Some("Uno."), Some("Dos.")));
        assert!(t.note.is_none() && t.missing.is_none());
        for outcome in [Outcome::Unsupported, Outcome::Failed("broke".into())] {
            let t = settled(outcome);
            assert!(t.done["One."].is_none() && t.done.len() == 2 && t.note.is_some());
        }
        // a language still to be downloaded is asked for again later
        let t = settled(Outcome::Download);
        assert!(t.done.is_empty() && t.missing.is_some_and(|m| (m.0.as_str(), m.1.as_str()) == ("el", "es")));
    }
}
