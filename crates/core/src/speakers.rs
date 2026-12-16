//! Who said what.
//!
//! Utterances are cut into phrases at pauses and sentence ends. A phrase of 1 s or more gets a voice print, and
//! joins the closest speaker so far or starts a new one. Shorter ones (0.6 to 1 s) go to the closest speaker without
//! changing anyone's print; anything shorter takes its neighbour's speaker. Naming a speaker saves their print, so the
//! voice is recognised in later recordings. A name keeps several prints, as a voice sounds different through another
//! microphone or room.
//!
//! Computing prints is slow and done by the caller: `phrases` says which are wanted, `label` uses them.
use crate::types::{Segment, Word, ends_sentence};
use serde::{Deserialize, Serialize};

/// A unit-length voice print.
pub type Print = Vec<f32>;

// Cosine similarities, as Earshot measured them on VoxConverse (305 speakers).
const JOIN: f32 = 0.42;
const NAMED: f32 = 0.5;
const SAME: f32 = 0.7;
const MAX_PRINTS: usize = 5;
const MIN_PHRASE: f64 = 1.0;
const SHORT_PHRASE: f64 = 0.6;
const PAUSE: f64 = 0.4;
/// A best guess is clear when it is this far ahead of the next, and at least `SUGGEST` similar.
const CLEAR: f32 = 0.15;
const SUGGEST: f32 = 0.3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPrint {
    pub print: Print,
    /// Phrases behind it.
    pub n: u32,
    /// The speaker it was first saved from.
    #[serde(default)]
    key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedVoice {
    pub name: String,
    pub prints: Vec<SavedPrint>,
}

/// A voice someone does (an impression, a character), kept apart from their own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedAct {
    pub of: String,
    /// Empty if not said.
    pub character: String,
    pub prints: Vec<SavedPrint>,
}

/// The voices remembered across recordings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voices {
    pub people: Vec<SavedVoice>,
    pub acts: Vec<SavedAct>,
}

fn likeness(print: &[f32], saved: &[SavedPrint]) -> f32 {
    saved.iter().map(|p| cosine(print, &p.print)).fold(-1.0, f32::max)
}

/// At most `MAX_PRINTS`, the least supported dropped.
fn cap(prints: &mut Vec<SavedPrint>) {
    while prints.len() > MAX_PRINTS {
        let least = (0..prints.len()).min_by_key(|&i| prints[i].n).unwrap();
        prints.remove(least);
    }
}

impl Voices {
    fn person(&mut self, name: &str) -> &mut SavedVoice {
        let i = self.people.iter().position(|v| v.name == name).unwrap_or_else(|| {
            self.people.push(SavedVoice { name: name.into(), prints: vec![] });
            self.people.len() - 1
        });
        &mut self.people[i]
    }

    fn act(&mut self, of: &str, character: &str) -> &mut SavedAct {
        let i = self.acts.iter().position(|a| a.of == of && a.character == character).unwrap_or_else(|| {
            self.acts.push(SavedAct { of: of.into(), character: character.into(), prints: vec![] });
            self.acts.len() - 1
        });
        &mut self.acts[i]
    }

    fn drop_empty(&mut self) {
        self.people.retain(|v| !v.prints.is_empty());
        self.acts.retain(|a| !a.prints.is_empty());
    }

    /// Forgets a person, and the voices they do.
    pub fn forget(&mut self, name: &str) {
        self.people.retain(|v| v.name != name);
        self.acts.retain(|a| a.of != name);
    }

    pub fn forget_act(&mut self, of: &str, character: &str) {
        self.acts.retain(|a| a.of != of || a.character != character);
    }

    /// Drops the print saved from one speaker of a recording, wherever it is.
    fn drop_print(&mut self, key: Option<&str>) {
        let Some(key) = key else { return };
        for prints in self.people.iter_mut().map(|v| &mut v.prints).chain(self.acts.iter_mut().map(|a| &mut a.prints)) {
            prints.retain(|p| p.key.as_deref() != Some(key));
        }
        self.drop_empty();
    }

    /// Moves the print saved from one speaker to another name (or drops it), forgetting a name left with none.
    fn move_print(&mut self, from: &str, to: Option<&str>, key: Option<&str>) {
        let Some(key) = key else { return };
        let Some(v) = self.people.iter_mut().find(|v| v.name == from) else { return };
        let Some(i) = v.prints.iter().position(|p| p.key.as_deref() == Some(key)) else { return };
        let print = v.prints.remove(i);
        if let Some(to) = to {
            self.person(to).prints.push(print);
        }
        self.drop_empty();
    }

    fn remember(&mut self, name: &str, speaker: &mut Speaker) {
        let (print, n) = (unit(&speaker.sum), speaker.n);
        let prints = &mut self.person(name).prints;
        if let Some(mine) = prints.iter_mut().find(|p| p.key.is_some() && p.key == speaker.key) {
            (mine.print, mine.n) = (print, n);
            return;
        }
        let closest = prints
            .iter_mut()
            .map(|p| (cosine(&print, &p.print), p))
            .filter(|(sim, _)| *sim >= SAME)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, p)) = closest {
            let sum: Print = p.print.iter().zip(&print).map(|(a, b)| a * p.n as f32 + b * n as f32).collect();
            p.print = unit(&sum);
            p.n = (p.n + n).min(50); // capped, so that it keeps adapting
            return;
        }
        let key = new_key();
        speaker.key = Some(key.clone());
        prints.push(SavedPrint { print, n, key: Some(key) });
        cap(prints);
    }
}

fn new_key() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_micros());
    format!("{now:x}-{}", COUNT.fetch_add(1, Ordering::Relaxed))
}

/// How a speaker belongs to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Part {
    /// The same person, whose voice split in two; `note` says how it differs ("on the phone").
    Same { note: String },
    /// That person doing a voice.
    Voice { character: String },
}

/// One speaker of a recording.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speaker {
    /// Sum of the prints of their phrases.
    sum: Print,
    n: u32,
    pub name: Option<String>,
    /// Recognised from a saved voice, rather than named by the user.
    pub auto: bool,
    /// Turned out to be this other speaker.
    merged: Option<usize>,
    key: Option<String>,
    /// Belongs to another speaker.
    pub under: Option<(usize, Part)>,
    /// Saved voices, and speakers here, that the user said this one isn't.
    not: Vec<String>,
    apart: Vec<usize>,
    /// The user set them on their own: not guessed as anyone.
    alone: bool,
    /// Made by hand for words given to them, not a blank for the next voice heard.
    made: bool,
    /// The user, heard by their own microphone: never taken for another, nor another for them.
    pub mine: bool,
}

/// Someone a speaker sounds like.
#[derive(Debug, Clone, PartialEq)]
pub enum Who {
    Saved(String),
    Here(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub who: Who,
    pub similarity: f32,
}

/// A phrase's print, kept so that its words can change hands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PhrasePrint {
    start: f64,
    end: f64,
    print: Print,
}

/// A stretch whose voice print is wanted for a speaker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    pub start: f64,
    pub end: f64,
    pub speaker: usize,
}

/// A run of words between pauses: indices into the segment's words, and its time.
#[derive(Debug, Clone, PartialEq)]
pub struct Phrase {
    pub words: std::ops::Range<usize>,
    pub start: f64,
    pub end: f64,
}

impl Phrase {
    fn seconds(&self) -> f64 {
        self.end - self.start
    }

    /// Long enough for a voice print to mean something.
    pub fn wants_print(&self) -> bool {
        self.seconds() >= SHORT_PHRASE
    }
}

pub fn phrases(words: &[Word]) -> Vec<Phrase> {
    let mut out: Vec<Phrase> = vec![];
    for (i, w) in words.iter().enumerate() {
        let fresh = i == 0 || w.start - words[i - 1].end >= PAUSE || ends_sentence(&words[i - 1].text);
        match out.last_mut().filter(|_| !fresh) {
            Some(p) => (p.words.end, p.end) = (i + 1, w.end),
            None => out.push(Phrase { words: i..i + 1, start: w.start, end: w.end }),
        }
    }
    out
}

#[derive(Debug, Clone)]
struct Guess {
    start: f64,
    end: f64,
    speaker: Option<usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Speakers {
    speakers: Vec<Speaker>,
    last: Option<usize>,
    #[serde(default)]
    phrases: Vec<PhrasePrint>,
    #[serde(skip)]
    guesses: Vec<Guess>,
}

impl Speakers {
    /// Speakers of this recording, leaving out those merged into others.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &Speaker)> {
        self.speakers.iter().enumerate().filter(|(_, s)| s.merged.is_none())
    }

    pub fn get(&self, id: usize) -> Option<&Speaker> {
        self.speakers.get(self.resolve(id))
    }

    /// What to call a speaker without a name by: the user, who has one, isn't counted.
    pub fn number(&self, id: usize) -> usize {
        id + 1 - self.speakers.iter().take(id).filter(|s| s.mine).count()
    }

    /// The speaker that this one was merged into, or itself.
    pub fn resolve(&self, mut id: usize) -> usize {
        while let Some(to) = self.speakers.get(id).and_then(|s| s.merged) {
            id = to;
        }
        id
    }

    fn parent(&self, id: usize, through_voices: bool) -> Option<usize> {
        match &self.speakers.get(id)?.under {
            Some((to, Part::Same { .. })) => Some(*to),
            Some((to, Part::Voice { .. })) if through_voices => Some(*to),
            _ => None,
        }
    }

    /// Whose turn a speaker's words are: the person they're part of (a voice someone does has its own turns).
    pub fn person(&self, id: usize) -> usize {
        let mut id = self.resolve(id);
        while let Some(to) = self.parent(id, false) {
            id = self.resolve(to);
        }
        id
    }

    /// The person behind a speaker, through the voices they do.
    pub fn behind(&self, id: usize) -> usize {
        let mut id = self.resolve(id);
        while let Some(to) = self.parent(id, true) {
            id = self.resolve(to);
        }
        id
    }

    /// The character, if this speaker is a voice someone does.
    pub fn character(&self, id: usize) -> Option<&str> {
        match &self.speakers.get(self.person(id))?.under {
            Some((_, Part::Voice { character })) => Some(character),
            _ => None,
        }
    }

    /// Speakers directly under this one.
    pub fn parts(&self, id: usize) -> Vec<usize> {
        self.iter().filter(|(_, s)| s.under.as_ref().is_some_and(|u| u.0 == id)).map(|(i, _)| i).collect()
    }

    /// The user, as heard by their own microphone.
    pub fn user(&mut self, name: &str) -> usize {
        self.fixed(name, true)
    }

    /// Everyone else, when voices aren't told apart.
    pub fn the_rest(&mut self, name: &str) -> usize {
        self.fixed(name, false)
    }

    fn fixed(&mut self, name: &str, mine: bool) -> usize {
        let there = self.speakers.iter().position(|s| s.mine == mine && s.made);
        let id = there.unwrap_or_else(|| {
            self.speakers.push(Speaker { name: Some(name.into()), made: true, mine, ..Default::default() });
            self.speakers.len() - 1
        });
        self.resolve(id)
    }

    /// Labels a segment's words, given a print for each phrase that wants one.
    pub fn label(&mut self, segment: &mut Segment, phrases: &[Phrase], prints: &[Option<Print>], voices: &Voices) {
        for (p, print) in phrases.iter().zip(prints) {
            if let Some(print) = print {
                self.phrases.push(PhrasePrint { start: p.start, end: p.end, print: print.clone() });
            }
        }
        if phrases.is_empty() {
            return;
        }
        let mut who: Vec<Option<usize>> = phrases
            .iter()
            .zip(prints)
            .map(|(p, print)| print.as_ref().filter(|_| p.seconds() >= MIN_PHRASE).map(|x| self.assign(x, voices)))
            .collect();
        for (w, print) in who.iter_mut().zip(prints) {
            if let (None, Some(print)) = (*w, print) {
                *w = self.nearest(print).map(|(id, _)| id);
            }
        }
        let mut last = self.last;
        for w in &mut who {
            *w = w.or(last);
            last = *w;
        }
        let first = who.iter().flatten().next().copied().unwrap_or_else(|| {
            // nothing long enough to judge yet: whoever is there, but the user
            let there = self.iter().find(|(_, s)| !s.mine).map(|(i, _)| i);
            there.unwrap_or_else(|| {
                self.speakers.push(Speaker::default());
                self.speakers.len() - 1
            })
        });
        for (p, w) in phrases.iter().zip(who) {
            let speaker = w.unwrap_or(first);
            for word in &mut segment.words[p.words.clone()] {
                (word.speaker, word.guess) = (Some(speaker), false);
            }
            self.last = Some(speaker);
        }
        self.guesses.retain(|g| g.end > segment.end);
    }

    fn nearest(&self, print: &[f32]) -> Option<(usize, f32)> {
        self.iter()
            .filter(|(_, s)| s.n > 0 && !s.mine)
            .map(|(i, s)| (i, cosine(print, &unit(&s.sum))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn assign(&mut self, print: &[f32], voices: &Voices) -> usize {
        let blank =
            self.iter().find(|(_, s)| s.n == 0 && s.name.is_none() && s.under.is_none() && !s.made).map(|(i, _)| i);
        let close = self.nearest(print).filter(|(_, sim)| *sim >= JOIN).map(|(i, _)| i);
        let id = blank.or(close).unwrap_or_else(|| {
            self.speakers.push(Speaker::default());
            self.speakers.len() - 1
        });
        self.add(id, print);
        self.recognise(id, voices);
        id
    }

    fn add(&mut self, id: usize, print: &[f32]) {
        let s = &mut self.speakers[id];
        s.sum.resize(print.len(), 0.0);
        s.sum.iter_mut().zip(print).for_each(|(a, b)| *a += b);
        s.n += 1;
    }

    /// Names a speaker after the closest saved voice, if close enough and not already here; or, if a voice someone does
    /// is closer, puts them under that person.
    fn recognise(&mut self, id: usize, voices: &Voices) {
        let s = &self.speakers[id];
        if s.alone || s.n == 0 || (!s.auto && (s.name.is_some() || s.under.is_some())) {
            return;
        }
        let print = unit(&s.sum);
        let here = |name: &str| {
            self.iter().any(|(i, o)| i != id && o.n > 0 && o.under.is_none() && o.name.as_deref() == Some(name))
        };
        let person = voices
            .people
            .iter()
            .filter(|v| !s.not.contains(&v.name) && !here(&v.name))
            .map(|v| (likeness(&print, &v.prints), v))
            .filter(|(sim, _)| *sim >= NAMED)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let done = |act: &SavedAct| {
            self.iter().any(|(i, o)| {
                let Some((to, Part::Voice { character })) = &o.under else { return false };
                i != id && *character == act.character && self.speakers[*to].name.as_ref() == Some(&act.of)
            })
        };
        let act = voices
            .acts
            .iter()
            .filter(|a| !s.not.contains(&a.of) && !done(a))
            .map(|a| (likeness(&print, &a.prints), a))
            .filter(|(sim, _)| *sim >= person.map_or(NAMED, |p| p.0))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, act)) = act {
            let found = self.iter().find(|(i, o)| *i != id && o.under.is_none() && o.name.as_ref() == Some(&act.of));
            let to = found.map(|(i, _)| i).unwrap_or_else(|| {
                // stands in for them until they speak
                self.speakers.push(Speaker { name: Some(act.of.clone()), auto: true, ..Default::default() });
                self.speakers.len() - 1
            });
            let s = &mut self.speakers[id];
            s.under = Some((to, Part::Voice { character: act.character.clone() }));
            (s.name, s.auto) = (None, true);
            return;
        }
        let name = person.map(|(_, v)| v.name.clone());
        let stub = name.as_ref().and_then(|name| {
            self.iter().find(|(i, o)| *i != id && o.n == 0 && o.auto && o.name.as_ref() == Some(name)).map(|(i, _)| i)
        });
        let s = &mut self.speakers[id];
        (s.auto, s.name, s.under) = (name.is_some(), name, None);
        if let Some(stub) = stub {
            self.move_parts(stub, id);
            self.speakers[stub].merged = Some(id);
        }
    }

    fn move_parts(&mut self, from: usize, to: usize) {
        for s in &mut self.speakers {
            if let Some((under, _)) = s.under.as_mut().filter(|u| u.0 == from) {
                *under = to;
            }
        }
    }

    /// Names a speaker and remembers their voice. Giving them another speaker's name makes the two one person.
    pub fn rename(&mut self, id: usize, name: &str, voices: &mut Voices) {
        let id = self.resolve(id);
        let name = name.trim();
        if name.is_empty() || id >= self.speakers.len() {
            return;
        }
        if self.speakers[id].under.is_some() {
            self.set_apart(id, voices); // named as someone of their own
        }
        let other =
            self.iter().find(|(i, s)| *i != id && s.under.is_none() && s.name.as_deref() == Some(name)).map(|(i, _)| i);
        let old = &self.speakers[id];
        if let Some(mine) = old.name.as_deref().filter(|n| !old.auto && *n != name) {
            voices.move_print(mine, other.is_none().then_some(name), old.key.as_deref());
        }
        let id = match other {
            None => id,
            Some(to) => {
                let from = std::mem::take(&mut self.speakers[id]);
                self.speakers[id].merged = Some(to);
                self.move_parts(id, to);
                let s = &mut self.speakers[to];
                s.sum.resize(s.sum.len().max(from.sum.len()), 0.0);
                s.sum.iter_mut().zip(&from.sum).for_each(|(a, b)| *a += b);
                s.n += from.n;
                to
            }
        };
        let s = &mut self.speakers[id];
        (s.name, s.auto, s.alone) = (Some(name.into()), false, false);
        if s.n > 0 {
            voices.remember(name, s);
        }
        self.save_parts(id, voices);
    }

    /// Puts a speaker under another: the same person, or that person doing a voice. Their own parts come along.
    pub fn put_under(&mut self, id: usize, to: usize, part: Part, voices: &mut Voices) {
        let (id, mut to) = (self.resolve(id), self.person(to));
        if id >= self.speakers.len() || to >= self.speakers.len() || self.behind(to) == id {
            return;
        }
        if let Some((person, _)) = &self.speakers[to].under {
            to = *person; // a voice of a voice: the person doing it
        }
        if !self.speakers[id].auto {
            voices.drop_print(self.speakers[id].key.as_deref());
        }
        self.move_parts(id, to);
        let s = &mut self.speakers[id];
        (s.name, s.auto, s.alone, s.key) = (None, false, false, None);
        s.under = Some((to, part));
        self.save_parts(to, voices);
    }

    /// Puts a speaker back on their own, unnamed, forgetting what was saved from them under someone else.
    pub fn set_apart(&mut self, id: usize, voices: &mut Voices) {
        let id = self.resolve(id);
        let Some(s) = self.speakers.get_mut(id) else { return };
        if s.under.take().is_some() {
            voices.drop_print(s.key.as_deref());
            (s.name, s.auto, s.key) = (None, false, None);
        } else if let Some(name) = s.name.take_if(|_| s.auto) {
            s.not.push(name);
            s.auto = false;
        }
        s.alone = true;
    }

    /// Says that a speaker isn't someone suggested.
    pub fn reject(&mut self, id: usize, who: &Who) {
        let id = self.resolve(id);
        let Some(s) = self.speakers.get_mut(id) else { return };
        match who {
            Who::Here(other) => s.apart.push(*other),
            Who::Saved(name) => {
                s.not.push(name.clone());
                if s.auto && s.name.as_ref() == Some(name) {
                    (s.name, s.auto) = (None, false);
                }
            }
        }
    }

    pub fn set_note(&mut self, id: usize, text: &str) {
        let id = self.resolve(id);
        if let Some((_, Part::Same { note })) = self.speakers.get_mut(id).and_then(|s| s.under.as_mut()) {
            *note = text.trim().into();
        }
    }

    /// Saves the prints of a named person's parts: one more of theirs, or a voice they do.
    fn save_parts(&mut self, id: usize, voices: &mut Voices) {
        let Some(name) = self.speakers[id].name.clone() else { return };
        for part in self.parts(id) {
            let s = &mut self.speakers[part];
            let Some((_, how)) = &s.under else { continue };
            if s.n == 0 || s.auto {
                continue; // nothing to save, or recognised: saved already
            }
            voices.drop_print(s.key.as_deref());
            let key = new_key();
            let print = SavedPrint { print: unit(&s.sum), n: s.n, key: Some(key.clone()) };
            let prints = match how {
                Part::Same { .. } => &mut voices.person(&name).prints,
                Part::Voice { character } => &mut voices.act(&name, character).prints,
            };
            prints.push(print);
            cap(prints);
            s.key = Some(key);
        }
    }

    /// Who a speaker sounds like, closest first: saved voices not here yet, and other speakers.
    pub fn suggest(&self, id: usize, voices: &Voices) -> Vec<Suggestion> {
        let id = self.resolve(id);
        let Some(s) = self.speakers.get(id).filter(|s| s.n > 0) else { return vec![] };
        let print = unit(&s.sum);
        let here = |name: &str| self.iter().any(|(i, o)| i != id && o.n > 0 && o.name.as_deref() == Some(name));
        let saved = voices
            .people
            .iter()
            .filter(|v| !s.not.contains(&v.name) && !here(&v.name) && s.name.as_ref() != Some(&v.name))
            .map(|v| Suggestion { who: Who::Saved(v.name.clone()), similarity: likeness(&print, &v.prints) });
        let others = self
            .iter()
            .filter(|(i, o)| {
                let apart = s.apart.contains(i) || o.apart.contains(&id);
                *i != id && o.n > 0 && o.under.is_none() && self.behind(id) != *i && !apart
            })
            .map(|(i, o)| {
                // as close as to them here, or to any print saved for them
                let known = o.name.as_ref().and_then(|n| voices.people.iter().find(|v| v.name == *n));
                let similarity = cosine(&print, &unit(&o.sum)).max(known.map_or(-1.0, |v| likeness(&print, &v.prints)));
                Suggestion { who: Who::Here(i), similarity }
            });
        let mut all: Vec<Suggestion> = saved.chain(others).collect();
        all.sort_by(|a, b| b.similarity.total_cmp(&a.similarity));
        all
    }

    /// The best suggestion for a speaker, and whether it is clear: by how far ahead it is, not by its score.
    pub fn best_guess(&self, id: usize, voices: &Voices) -> Option<(Suggestion, bool)> {
        let mut all = self.suggest(id, voices).into_iter();
        let top = all.next().filter(|s| s.similarity >= SUGGEST)?;
        let next = all.next().map_or(0.0, |s| s.similarity.max(0.0));
        let clear = top.similarity - next >= CLEAR;
        Some((top, clear))
    }

    /// Gives the words between two times to another speaker (`None`: someone new). Prints follow the words: those of the
    /// phrases touched are taken back, and the stretches that need new ones are returned, for `add_print`.
    pub fn give(
        &mut self,
        segments: &mut [Segment],
        (from, to): (f64, f64),
        who: Option<usize>,
        voices: &Voices,
    ) -> (usize, Vec<Wanted>) {
        let who = who.map(|w| self.resolve(w)).unwrap_or_else(|| {
            self.speakers.push(Speaker { made: true, ..Default::default() });
            self.speakers.len() - 1
        });
        let mut words: Vec<&mut Word> = segments
            .iter_mut()
            .flat_map(|s| &mut s.words)
            .filter(|w| w.start >= from - 1e-6 && w.end <= to + 1e-6)
            .collect();
        let (Some(first), Some(last)) = (words.first(), words.last()) else { return (who, vec![]) };
        let (from, to) = (first.start, last.end);
        let mut wanted = vec![];
        let mut touched = vec![who];
        let overlapping: Vec<PhrasePrint> = self.phrases.extract_if(.., |p| p.end > from && p.start < to).collect();
        for p in overlapping {
            let owner = words.iter().find(|w| w.start < p.end && w.end > p.start).and_then(|w| w.speaker);
            let Some(owner) = owner.map(|o| self.resolve(o)) else { continue };
            if p.end - p.start >= MIN_PHRASE {
                let s = &mut self.speakers[owner];
                s.sum.iter_mut().zip(&p.print).for_each(|(a, b)| *a -= b);
                s.n = s.n.saturating_sub(1);
                if s.n == 0 {
                    s.sum.fill(0.0);
                }
                touched.push(owner);
            }
            wanted.push(Wanted { start: p.start, end: from, speaker: owner });
            wanted.push(Wanted { start: to, end: p.end, speaker: owner });
        }
        wanted.push(Wanted { start: from, end: to, speaker: who });
        wanted.retain(|w| w.end - w.start >= MIN_PHRASE);
        for w in &mut words {
            (w.speaker, w.guess) = (Some(who), false);
        }
        for id in touched {
            self.recognise(id, voices);
        }
        (who, wanted)
    }

    /// Adds a print asked for by `give`.
    pub fn add_print(&mut self, wanted: Wanted, print: Print, voices: &Voices) {
        let id = self.resolve(wanted.speaker);
        self.add(id, &print);
        self.phrases.push(PhrasePrint { start: wanted.start, end: wanted.end, print });
        self.recognise(id, voices);
    }

    /// The earliest finished phrase still being spoken that nobody has guessed, with its segment's index.
    pub fn wants_guess(&self, pending: &[Segment], now: f64) -> Option<Phrase> {
        if !self.iter().any(|(_, s)| s.n > 0) {
            return None;
        }
        pending.iter().enumerate().find_map(|(k, s)| {
            let ps = phrases(&s.words);
            let n = ps.len();
            ps.into_iter().enumerate().find_map(|(i, p)| {
                let finished = i + 1 < n || k + 1 < pending.len() || now - p.end >= PAUSE;
                let guessed = || {
                    let overlap = |g: &Guess| g.end.min(p.end) - g.start.max(p.start);
                    self.guesses.iter().any(|g| overlap(g) > p.seconds() / 2.0)
                };
                (finished && p.wants_print() && !guessed()).then_some(p)
            })
        })
    }

    pub fn guess(&mut self, phrase: &Phrase, print: &[f32]) {
        let speaker = self.nearest(print).filter(|(_, sim)| *sim >= JOIN).map(|(i, _)| i);
        self.guesses.push(Guess { start: phrase.start, end: phrase.end, speaker });
    }

    /// Marks pending words with the speakers guessed.
    pub fn annotate(&self, pending: &mut [Segment]) {
        for w in pending.iter_mut().flat_map(|s| &mut s.words) {
            let t = (w.start + w.end) / 2.0;
            if let Some(id) = self.guesses.iter().find(|g| (g.start..=g.end).contains(&t)).and_then(|g| g.speaker) {
                (w.speaker, w.guess) = (Some(id), true);
            }
        }
    }
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub fn unit(v: &[f32]) -> Print {
    let n = cosine(v, v).sqrt();
    let n = if n == 0.0 { 1.0 } else { n };
    v.iter().map(|x| x / n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice is a direction; a recording condition (`j`) nudges it.
    fn axis(i: usize, j: usize, mix: f32) -> Print {
        let mut v = vec![0.0; 256];
        v[i] = 1.0 - mix;
        v[j] += mix;
        unit(&v)
    }
    fn alice() -> Print {
        axis(0, 1, 0.0)
    }
    fn alice_tab() -> Print {
        axis(0, 1, 0.6)
    }
    fn bob() -> Print {
        axis(5, 6, 0.0)
    }

    /// Labels one 2 s phrase per print; returns who said each.
    fn hear(s: &mut Speakers, prints: &[Print], voices: &Voices) -> Vec<usize> {
        prints
            .iter()
            .map(|p| {
                let words = vec![Word::new("hola.", 0.0, 2.0)];
                let mut seg = Segment { end: 2.0, words, ..Default::default() };
                let ps = phrases(&seg.words);
                s.label(&mut seg, &ps, &[Some(p.clone())], voices);
                seg.words[0].speaker.unwrap()
            })
            .collect()
    }

    #[test]
    fn the_user_is_never_taken_for_another() {
        let (mut s, v) = (Speakers::default(), Voices::default());
        let me = s.user("Yo");
        assert_eq!((me, s.user("Yo")), (0, 0));
        // nothing long enough to judge: it's still not the user
        let mut short = Segment { end: 0.3, words: vec![Word::new("vale.", 0.0, 0.3)], ..Default::default() };
        let ps = phrases(&short.words);
        s.label(&mut short, &ps, &[None], &v);
        assert_eq!(short.words[0].speaker, Some(1));
        assert_eq!(hear(&mut s, &[alice(), bob()], &v), [1, 2]);
        // even with a voice of theirs, given by hand
        s.add(me, &alice());
        assert_eq!(hear(&mut s, &[alice()], &v), [1]);
        let rest = s.the_rest("Los demás");
        assert!(rest != me && s.the_rest("Los demás") == rest && s.user("Yo") == me);
        assert!(s.get(me).unwrap().mine);
        assert_eq!((s.number(1), s.number(2)), (1, 2));
    }

    fn counts(v: &Voices) -> Vec<(&str, usize)> {
        v.people.iter().map(|v| (v.name.as_str(), v.prints.len())).collect()
    }

    #[test]
    fn voices_are_told_apart_and_recognised_later() {
        let (mut s, mut v) = (Speakers::default(), Voices::default());
        assert_eq!(hear(&mut s, &[alice(), bob(), alice()], &v), [0, 1, 0]);
        s.rename(0, "Alice", &mut v);
        let mut again = Speakers::default();
        hear(&mut again, &[bob(), alice()], &v);
        assert_eq!(again.get(0).unwrap().name, None);
        assert_eq!(again.get(1).unwrap().name.as_deref(), Some("Alice"));
    }

    #[test]
    fn a_voice_that_sounds_different_gets_a_second_print() {
        let mut v = Voices::default();
        for print in [alice(), alice_tab()] {
            let mut s = Speakers::default();
            hear(&mut s, &[print], &v);
            s.rename(0, "Alice", &mut v);
        }
        assert_eq!(counts(&v), [("Alice", 2)]);
    }

    #[test]
    fn the_same_voice_again_merges_into_its_print() {
        let mut v = Voices::default();
        for print in [alice(), axis(0, 2, 0.1)] {
            let mut s = Speakers::default();
            hear(&mut s, &[print], &v);
            s.rename(0, "Alice", &mut v);
        }
        assert_eq!(counts(&v), [("Alice", 1)]);
        assert_eq!(v.people[0].prints[0].n, 2);
    }

    #[test]
    fn giving_another_speakers_name_merges_them() {
        let (mut s, mut v) = (Speakers::default(), Voices::default());
        let far = axis(0, 1, 0.7);
        assert_eq!(hear(&mut s, &[alice(), bob(), far.clone()], &v), [0, 1, 2]);
        s.rename(0, "Alice", &mut v);
        s.rename(2, "Alice", &mut v);
        assert_eq!(s.person(2), 0);
        assert_eq!(hear(&mut s, &[far], &v), [0]);
        assert_eq!(s.iter().count(), 2);
    }

    #[test]
    fn correcting_a_name_renames_the_voice() {
        let (mut s, mut v) = (Speakers::default(), Voices::default());
        hear(&mut s, &[alice()], &v);
        s.rename(0, "Alcie", &mut v);
        s.rename(0, "Alice", &mut v);
        assert_eq!(counts(&v), [("Alice", 1)]);
    }

    #[test]
    fn renaming_someone_recognised_keeps_the_saved_voice() {
        let (mut s, mut v) = (Speakers::default(), Voices::default());
        hear(&mut s, &[alice()], &v);
        s.rename(0, "Alice", &mut v);
        let mut other = Speakers::default();
        hear(&mut other, &[alice()], &v);
        other.rename(0, "Carol", &mut v);
        assert_eq!(counts(&v), [("Alice", 1), ("Carol", 1)]);
    }

    #[test]
    fn short_phrases_take_their_neighbours_speaker() {
        let mut s = Speakers::default();
        let words = vec![Word::new("sí.", 0.0, 0.3), Word::new("claro que sí.", 0.4, 2.4), Word::new("no.", 2.5, 2.8)];
        let mut seg = Segment { end: 3.0, words, ..Default::default() };
        let ps = phrases(&seg.words);
        assert_eq!(ps.iter().map(Phrase::wants_print).collect::<Vec<_>>(), [false, true, false]);
        s.label(&mut seg, &ps, &[None, Some(bob()), None], &Voices::default());
        assert!(seg.words.iter().all(|w| w.speaker == Some(0)));
    }

    #[test]
    fn guesses_do_not_change_anyones_print() {
        let (mut s, v) = (Speakers::default(), Voices::default());
        hear(&mut s, &[alice(), bob()], &v);
        let before = s.speakers.clone();
        let seg = Segment { start: 5.0, end: 8.0, words: vec![Word::new("hola", 5.0, 7.0)], ..Default::default() };
        let mut pending = vec![seg];
        assert!(s.wants_guess(&pending, 7.1).is_none()); // not finished yet
        let p = s.wants_guess(&pending, 7.5).unwrap();
        s.guess(&p, &bob());
        s.annotate(&mut pending);
        assert_eq!((pending[0].words[0].speaker, pending[0].words[0].guess), (Some(1), true));
        assert!(s.wants_guess(&pending, 7.5).is_none());
        assert_eq!(s.speakers, before);
    }

    fn doing(character: &str) -> Part {
        Part::Voice { character: character.into() }
    }

    fn same() -> Part {
        Part::Same { note: String::new() }
    }

    #[test]
    fn a_voice_someone_does_is_kept_apart_and_recognised_as_them_doing_it() {
        let (tom, commentator) = (axis(10, 11, 0.0), axis(20, 21, 0.0));
        let (mut s, mut v) = (Speakers::default(), Voices::default());
        hear(&mut s, &[tom.clone(), commentator.clone()], &v);
        s.put_under(1, 0, doing("a commentator"), &mut v);
        assert!(v.acts.is_empty()); // Tom has no name yet
        s.rename(0, "Tom", &mut v);
        assert_eq!((s.person(1), s.behind(1), s.character(1)), (1, 0, Some("a commentator")));
        assert_eq!(counts(&v), [("Tom", 1)]);
        assert_eq!((v.acts[0].of.as_str(), v.acts[0].prints.len()), ("Tom", 1));
        let mut again = Speakers::default();
        let heard = hear(&mut again, &[commentator, tom], &v);
        assert_eq!(again.character(heard[0]), Some("a commentator"));
        assert_eq!(again.behind(heard[0]), again.person(heard[1])); // the stand-in gave way to Tom
        assert_eq!(again.get(heard[1]).unwrap().name.as_deref(), Some("Tom"));
        v.forget("Tom");
        assert_eq!(v, Voices::default());
    }

    #[test]
    fn one_person_split_in_two_is_shown_as_one_and_can_be_undone() {
        let (mut s, mut v) = (Speakers::default(), Voices::default());
        hear(&mut s, &[alice(), bob(), axis(0, 1, 0.85)], &v);
        s.rename(0, "Alice", &mut v);
        s.put_under(2, 0, same(), &mut v);
        assert_eq!((s.person(2), counts(&v)), (0, vec![("Alice", 2)]));
        s.put_under(0, 2, same(), &mut v); // under a part of its own: refused
        assert!(s.get(0).unwrap().under.is_none());
        s.set_apart(2, &mut v);
        assert_eq!((s.person(2), counts(&v)), (2, vec![("Alice", 1)]));
    }

    #[test]
    fn a_best_guess_is_clear_by_how_far_ahead_it_is() {
        let mut v = Voices::default();
        for (name, print) in [("Alice", alice()), ("Toby", axis(0, 3, 0.7))] {
            let mut s = Speakers::default();
            hear(&mut s, &[print], &Voices::default());
            s.rename(0, name, &mut v);
        }
        for (print, name, clear) in [(axis(0, 1, 0.5), "Alice", true), (axis(0, 3, 0.45), "Toby", false)] {
            let mut s = Speakers::default();
            hear(&mut s, &[print], &Voices::default());
            let (top, is_clear) = s.best_guess(0, &v).unwrap();
            assert_eq!((top.who.clone(), is_clear), (Who::Saved(name.into()), clear), "{top:?}");
            s.reject(0, &top.who);
            assert_ne!(s.best_guess(0, &v).map(|g| g.0.who), Some(top.who));
        }
    }

    #[test]
    fn words_given_to_someone_new_take_their_print_along() {
        let (mut s, v) = (Speakers::default(), Voices::default());
        let words = (0..4).map(|i| Word::new("uno", f64::from(i), f64::from(i) + 1.0)).collect();
        let mut seg = [Segment { end: 4.0, words, ..Default::default() }];
        let ps = phrases(&seg[0].words);
        s.label(&mut seg[0], &ps, &[Some(alice())], &v);
        let (id, wanted) = s.give(&mut seg, (2.0, 4.0), None, &v);
        assert_eq!(seg[0].words.iter().map(|w| w.speaker.unwrap()).collect::<Vec<_>>(), [0, 0, 1, 1]);
        assert_eq!(
            wanted.iter().map(|w| (w.start, w.end, w.speaker)).collect::<Vec<_>>(),
            [(0.0, 2.0, 0), (2.0, 4.0, 1)]
        );
        s.add_print(wanted[0], alice(), &v);
        s.add_print(wanted[1], bob(), &v);
        assert_eq!((s.speakers[0].n, s.speakers[id].n, s.phrases.len()), (1, 1, 2));
        assert!(cosine(&unit(&s.speakers[id].sum), &bob()) > 0.99);
        // and the state comes back as it was
        let kept: Speakers = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!((kept.speakers, kept.phrases), (s.speakers, s.phrases));
    }
}
