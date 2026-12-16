//! A transcript being made, as a page is told of it: only what has changed since the last time.
use crate::lock;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use transcriber_core::export::paragraphs;
use transcriber_core::types::{Segment, join_words};
use transcriber_engine::session::{Shared, Transcript};

/// How a speaker is called.
pub type Names = fn(&Transcript, usize) -> String;

/// How far along it is, which only the app knows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct State {
    /// What is being done before listening, such as loading the model.
    pub busy: Option<String>,
    pub running: bool,
    /// What went wrong.
    pub problem: Option<String>,
    pub title: String,
    /// In a call: whether the user's voice is heard too.
    pub voice: Option<bool>,
}

/// What the app shares of one transcript.
pub struct Live {
    pub shared: Arc<Shared>,
    names: Names,
    state: Mutex<State>,
    mute: AtomicBool,
}

impl Live {
    pub fn new(shared: Arc<Shared>, names: Names, state: State) -> Arc<Self> {
        Arc::new(Self { shared, names, state: Mutex::new(state), mute: AtomicBool::new(false) })
    }

    pub fn set(&self, state: State) {
        *lock(&self.state) = state;
    }

    /// A page asks for the user not to be heard. There's no asking for the opposite: that's done in the app.
    pub(crate) fn mute(&self) {
        self.mute.store(true, Relaxed);
    }

    /// Whether a page has asked for it since the last time.
    pub fn take_mute(&self) -> bool {
        self.mute.swap(false, Relaxed)
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Paragraph {
    /// Which of the speakers' colours, and the name.
    speaker: Option<(usize, String)>,
    start: f64,
    text: String,
    /// It may still change.
    pending: bool,
}

/// The paragraphs from the first that isn't as it was.
#[derive(Debug, Serialize)]
pub struct Words {
    pub from: usize,
    pub paragraphs: Vec<Paragraph>,
}

/// What a page has been told.
#[derive(Default)]
pub struct Told {
    version: Option<u64>,
    paragraphs: Vec<Paragraph>,
    state: Option<State>,
    /// Up to when the level has been told.
    heard: f64,
}

impl Told {
    pub fn state(&mut self, live: &Live) -> Option<State> {
        let now = live.state();
        (self.state.as_ref() != Some(&now)).then(|| {
            self.state = Some(now.clone());
            now
        })
    }

    pub fn words(&mut self, live: &Live) -> Option<Words> {
        let version = live.shared.version();
        if self.version == Some(version) {
            return None;
        }
        self.version = Some(version);
        let t = live.shared.read();
        let of = |segments: &[Segment], pending: bool| -> Vec<Paragraph> {
            paragraphs(segments, |s| t.speakers.person(s))
                .iter()
                .map(|p| Paragraph {
                    speaker: p.speaker.map(|s| (t.speakers.behind(s), (live.names)(&t, s))),
                    start: p.words[0].start,
                    text: join_words(p.words.iter().copied()),
                    pending,
                })
                .collect()
        };
        let mut pending: Vec<Paragraph> = vec![];
        for p in of(&t.pending, true) {
            // words whose speaker isn't known yet go on with the last one's
            match pending.last_mut().filter(|_| p.speaker.is_none()) {
                Some(last) => last.text = format!("{} {}", last.text, p.text),
                None => pending.push(p),
            }
        }
        let now = [of(&t.segments, false), pending].concat();
        drop(t);
        let same = self.paragraphs.iter().zip(&now).take_while(|(a, b)| a == b).count();
        if same == now.len() && same == self.paragraphs.len() {
            return None;
        }
        let words = Words { from: same, paragraphs: now[same..].to_vec() };
        self.paragraphs = now;
        Some(words)
    }

    /// How long it has been listening, and how loud it has been since the last time.
    pub fn level(&mut self, live: &Live) -> Option<(f64, f32)> {
        let t = live.shared.read();
        let now = t.loudness.duration();
        if now <= self.heard {
            return None;
        }
        let level = t.loudness.peak(self.heard.max(now - 0.5), now);
        self.heard = now;
        Some((now, level))
    }
}
