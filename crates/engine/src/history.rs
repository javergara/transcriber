//! Transcripts kept on this Mac, with the sound of live ones: opening the same audio again shows its transcript, and one
//! that was interrupted carries on where it stopped.
use crate::files;
use crate::recogniser::Options;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use transcriber_core::speakers::Speakers;
use transcriber_core::types::Segment;

const INDEX: &str = "history/index.json";
const EDGE: u64 = 1 << 20;

/// Where a transcript's sound came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Microphone,
    App,
    Tab,
    #[default]
    File,
    Podcast,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    /// The title, which the user can change.
    pub name: String,
    pub kind: Kind,
    /// The sound: the user's file, or the recording kept with the transcript.
    pub audio: Option<PathBuf>,
    pub duration: f64,
    /// Seconds since 1970.
    pub created_at: u64,
    /// The model's id, the language heard, and how many times faster than real time it went.
    pub model: String,
    pub language: Option<String>,
    pub speed: Option<f64>,
    /// Where the sound was downloaded from.
    pub address: Option<String>,
    pub complete: bool,
    /// How many pieces of a long recording are done.
    pub chunks: usize,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Contents {
    pub segments: Vec<Segment>,
    pub speakers: Speakers,
}

fn now() -> std::time::Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn hex(hash: Sha256) -> String {
    hash.finalize()[..12].iter().map(|b| format!("{b:02x}")).collect()
}

impl Entry {
    /// For a file, known by its size and the start and end of it, and by what changes the words.
    pub fn for_file(path: &Path, model: &str, options: &Options) -> Result<Self> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut hash = Sha256::new();
        hash.update(size.to_le_bytes());
        let mut edge = vec![];
        file.by_ref().take(EDGE).read_to_end(&mut edge)?;
        file.seek(SeekFrom::Start(size.saturating_sub(EDGE).max(edge.len() as u64)))?;
        file.take(EDGE).read_to_end(&mut edge)?;
        hash.update(&edge);
        hash.update(format!("{model}|{:?}|{}", options.language, options.clean));
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem).to_owned();
        Ok(Self { audio: Some(path.into()), model: model.into(), ..Self::new(hex(hash), name) })
    }

    pub fn for_live(name: String, kind: Kind, model: &str) -> Self {
        Self { kind, model: model.into(), ..Self::new(format!("live-{:x}", now().as_millis()), name) }
    }

    fn new(id: String, name: String) -> Self {
        Self { id, name, created_at: now().as_secs(), ..Default::default() }
    }

    /// Where a live transcript's sound is kept.
    pub fn recording(&self) -> PathBuf {
        files::folder().join(format!("history/{}.wav", self.id))
    }

    fn contents(&self) -> String {
        format!("history/{}.json", self.id)
    }

    /// Just the words, to search in.
    fn text(&self) -> PathBuf {
        files::folder().join(format!("history/{}.txt", self.id))
    }

    pub fn load(&self) -> Contents {
        files::load(&self.contents())
    }

    /// The space it takes, without the user's own file.
    pub fn bytes(&self) -> u64 {
        let size = |p: PathBuf| fs::metadata(p).map_or(0, |m| m.len());
        size(files::folder().join(self.contents())) + size(self.recording())
    }
}

/// Saves come from more than one thread.
static LOCK: Mutex<()> = Mutex::new(());

/// Everything kept, newest first.
pub fn list() -> Vec<Entry> {
    files::load(INDEX)
}

pub fn find(id: &str) -> Option<Entry> {
    list().into_iter().find(|e| e.id == id)
}

fn plain(text: &str) -> String {
    text.to_lowercase()
}

/// The entries whose title or words have all the words asked for, in the same order.
pub fn search(query: &str) -> Vec<Entry> {
    let wanted: Vec<String> = plain(query).split_whitespace().map(Into::into).collect();
    list()
        .into_iter()
        .filter(|e| {
            let text = plain(&e.name) + "\n" + &fs::read_to_string(e.text()).unwrap_or_default();
            wanted.iter().all(|w| text.contains(w))
        })
        .collect()
}

pub fn save(entry: Entry, contents: &Contents) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    files::save(&entry.contents(), contents)?;
    let text: Vec<String> = contents.segments.iter().map(|s| plain(&s.text)).collect();
    files::write(&entry.text(), text.join("\n").as_bytes())?;
    let mut all = list();
    match all.iter_mut().find(|e| e.id == entry.id) {
        Some(known) => *known = entry,
        None => all.insert(0, entry),
    }
    all.sort_by_key(|e| std::cmp::Reverse(e.created_at));
    files::save(INDEX, &all)
}

pub fn rename(id: &str, name: &str) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = list();
    if let Some(entry) = all.iter_mut().find(|e| e.id == id).filter(|_| !name.trim().is_empty()) {
        entry.name = name.trim().into();
        files::save(INDEX, &all)?;
    }
    Ok(())
}

pub fn delete(id: &str) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = list();
    all.iter().filter(|e| e.id == id).for_each(remove_files);
    all.retain(|e| e.id != id);
    files::save(INDEX, &all)
}

fn remove_files(entry: &Entry) {
    let _ = fs::remove_file(files::folder().join(entry.contents()));
    let _ = fs::remove_file(entry.recording());
    let _ = fs::remove_file(entry.text());
    if let Some(audio) = &entry.audio {
        crate::podcasts::delete(audio);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcripts_come_back_can_be_found_and_deleted() {
        let home = tempfile::tempdir().unwrap();
        // SAFETY: the only test in this binary that touches the environment or the app's folder.
        unsafe { std::env::set_var("TRANSCRIBER_HOME", home.path()) };
        let file = home.path().join("a.wav");
        fs::write(&file, vec![7; 3 << 20]).unwrap();
        let options = Options::default();
        let entry = Entry::for_file(&file, "nano", &options).unwrap();
        assert_eq!((entry.name.as_str(), &entry.id), ("a", &Entry::for_file(&file, "nano", &options).unwrap().id));
        let clean = Options { clean: true, ..Default::default() };
        assert_ne!(entry.id, Entry::for_file(&file, "nano", &clean).unwrap().id);
        assert_ne!(entry.id, Entry::for_file(&file, "other", &options).unwrap().id);

        let said = |text: &str| Contents {
            segments: vec![Segment { text: text.into(), end: 2.0, ..Default::default() }],
            ..Default::default()
        };
        save(Entry { created_at: 1, ..entry.clone() }, &said("Hola, ¿Qué tal?")).unwrap();
        assert_eq!(find(&entry.id).unwrap().load().segments, said("Hola, ¿Qué tal?").segments);
        let live = Entry::for_live("Reunión".into(), Kind::Microphone, "nano");
        fs::write(live.recording(), b"wav").unwrap();
        save(live.clone(), &said("El presupuesto")).unwrap();
        rename(&entry.id, " Saludo ").unwrap();
        rename(&entry.id, "  ").unwrap();
        save(find(&entry.id).unwrap(), &said("Hola, ¿Qué tal?")).unwrap();
        // saving again doesn't change the order
        assert_eq!(list().iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Reunión", "Saludo"]);
        let names = |q| search(q).into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!((names("QUÉ hola"), names("reunión presupuesto")), (vec!["Saludo".into()], vec!["Reunión".into()]));
        assert!(names("hola presupuesto").is_empty());

        delete(&live.id).unwrap();
        assert!(!live.recording().exists() && find(&live.id).is_none());
        delete(&entry.id).unwrap();
        assert!(file.exists()); // the user's file is never touched
        assert!(list().is_empty());
    }
}
