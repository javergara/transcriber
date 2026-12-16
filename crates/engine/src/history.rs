//! Transcripts kept on this Mac, with the sound of live ones: opening the same audio again shows its transcript, and one
//! that was interrupted carries on where it stopped.
use crate::files;
use crate::recogniser::Options;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use transcriber_core::language::fold;
use transcriber_core::speakers::Speakers;
use transcriber_core::types::Segment;

const INDEX: &str = "history/index.json";
const FOLDERS: &str = "history/folders.json";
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

/// Who gave a transcript its name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Named {
    /// The app, from where the sound came from.
    #[default]
    App,
    /// A language model, from what was said.
    Suggested,
    User,
}

/// Where the user puts transcripts together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: String,
    /// The title, which the user can change.
    pub name: String,
    pub named: Named,
    /// The name it had before one was suggested, and who gave it.
    pub before: Option<(String, Named)>,
    /// The id of its folder. Only `move_to` changes it.
    pub folder: Option<String>,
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

    /// Takes the name the user gives it.
    pub fn rename(&mut self, name: &str) {
        (self.name, self.named, self.before) = (name.trim().into(), Named::User, None);
    }

    /// Takes a suggested name, which can be taken back.
    pub fn suggest(&mut self, name: &str) {
        let old = (std::mem::replace(&mut self.name, name.into()), self.named);
        if self.named != Named::Suggested {
            self.before = Some(old);
        }
        self.named = Named::Suggested;
    }

    /// Goes back to the name it had before one was suggested.
    pub fn take_back(&mut self) {
        if let Some((name, named)) = self.before.take() {
            (self.name, self.named) = (name, named);
        }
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
        // one that was open may have been moved since
        Some(known) => *known = Entry { folder: known.folder.take(), ..entry },
        None => all.insert(0, entry),
    }
    all.sort_by_key(|e| std::cmp::Reverse(e.created_at));
    files::save(INDEX, &all)
}

/// Changes an entry, if it's still there.
pub fn change(id: &str, f: impl FnOnce(&mut Entry)) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = list();
    if let Some(entry) = all.iter_mut().find(|e| e.id == id) {
        f(entry);
        files::save(INDEX, &all)?;
    }
    Ok(())
}

/// Gives it the name the user wants.
pub fn rename(id: &str, name: &str) -> Result<()> {
    if name.trim().is_empty() { Ok(()) } else { change(id, |e| e.rename(name)) }
}

// ---- folders

/// The user's folders, in alphabetical order.
pub fn folders() -> Vec<Folder> {
    let mut all: Vec<Folder> = files::load(FOLDERS);
    all.sort_by_cached_key(|f| fold(&f.name));
    all
}

fn called<'a>(all: &'a [Folder], name: &str) -> Option<&'a Folder> {
    all.iter().find(|f| fold(&f.name) == fold(name))
}

/// Makes a folder, or gives the one that already has that name.
pub fn create_folder(name: &str) -> Result<Folder> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let name = name.trim();
    ensure!(!name.is_empty(), "a folder needs a name");
    let mut all = folders();
    if let Some(known) = called(&all, name) {
        return Ok(known.clone());
    }
    let folder = Folder { id: format!("{:x}", now().as_nanos()), name: name.into() };
    all.push(folder.clone());
    files::save(FOLDERS, &all)?;
    Ok(folder)
}

pub fn rename_folder(id: &str, name: &str) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let name = name.trim();
    ensure!(!name.is_empty(), "a folder needs a name");
    let mut all = folders();
    ensure!(called(&all, name).is_none_or(|f| f.id == id), "there's already a folder called {name}");
    all.iter_mut().find(|f| f.id == id).context("that folder isn't there any more")?.name = name.into();
    files::save(FOLDERS, &all)
}

/// Deletes a folder, and nothing of what it has.
pub fn delete_folder(id: &str) -> Result<()> {
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = list();
    entries.iter_mut().filter(|e| e.folder.as_deref() == Some(id)).for_each(|e| e.folder = None);
    files::save(INDEX, &entries)?;
    let mut all = folders();
    all.retain(|f| f.id != id);
    files::save(FOLDERS, &all)
}

/// Puts a transcript in a folder, or out of any.
pub fn move_to(id: &str, folder: Option<&str>) -> Result<()> {
    ensure!(folder.is_none_or(|f| folders().iter().any(|x| x.id == f)), "that folder isn't there any more");
    change(id, |e| e.folder = folder.map(Into::into))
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

        in_folders(&entry.id, &live.id);
        names_are_suggested_and_taken_back(&live.id);

        delete(&live.id).unwrap();
        assert!(!live.recording().exists() && find(&live.id).is_none());
        delete(&entry.id).unwrap();
        assert!(file.exists()); // the user's file is never touched
        assert!(list().is_empty());
    }

    fn in_folders(a: &str, b: &str) {
        let shown = || folders().into_iter().map(|f| f.name).collect::<Vec<_>>();
        let of = |id: &str| find(id).unwrap().folder;
        assert!(shown().is_empty());
        let work = create_folder("  trabajo ").unwrap();
        let acme = create_folder("Acme").unwrap();
        let other = create_folder("Ángel").unwrap();
        assert_eq!(shown(), ["Acme", "Ángel", "trabajo"]);
        // one name, one folder; and it needs one
        assert_eq!(create_folder("TRABAJO").unwrap(), work);
        assert!(create_folder("  ").is_err());

        move_to(a, Some(&work.id)).unwrap();
        move_to(b, Some(&work.id)).unwrap();
        assert!(move_to(a, Some("gone")).is_err());
        assert_eq!((of(a), of(b)), (Some(work.id.clone()), Some(work.id.clone())));
        // one that was open before it was moved stays where it was put
        let open = Entry { folder: None, ..find(a).unwrap() };
        save(open, &Contents::default()).unwrap();
        assert_eq!(of(a), Some(work.id.clone()));
        move_to(a, None).unwrap();
        save(Entry { folder: Some(acme.id.clone()), ..find(a).unwrap() }, &Contents::default()).unwrap();
        assert_eq!(of(a), None);

        rename_folder(&work.id, " Proyectos ").unwrap();
        assert!(rename_folder(&work.id, "acme").is_err(), "there's one called that");
        rename_folder(&acme.id, "ACME").unwrap(); // but its own name can be written another way
        assert_eq!(shown(), ["ACME", "Ángel", "Proyectos"]);

        // what it had is kept
        delete_folder(&work.id).unwrap();
        assert_eq!((shown(), of(b)), (vec!["ACME".into(), "Ángel".into()], None));
        assert_eq!(list().len(), 2);
        delete_folder(&acme.id).unwrap();
        delete_folder(&other.id).unwrap();
        // a library from before there were folders
        let old: Entry = serde_json::from_str(r#"{"id":"x","name":"Reunión","complete":true}"#).unwrap();
        assert_eq!((old.folder, old.named, old.before), (None, Named::App, None));
    }

    fn names_are_suggested_and_taken_back(id: &str) {
        let now = || find(id).map(|e| (e.name, e.named, e.before.is_some())).unwrap();
        let is = |name: &str, named, before| assert_eq!(now(), (name.into(), named, before));
        is("Reunión", Named::App, false);
        change(id, |e| e.suggest("Presupuesto")).unwrap();
        change(id, |e| e.suggest("Recorte de enero")).unwrap();
        is("Recorte de enero", Named::Suggested, true);
        change(id, Entry::take_back).unwrap(); // to the first there was
        is("Reunión", Named::App, false);
        change(id, Entry::take_back).unwrap();
        is("Reunión", Named::App, false);
        change(id, |e| e.suggest("Presupuesto")).unwrap();
        rename(id, "Lo mío").unwrap();
        is("Lo mío", Named::User, false);
        // asked for by the user, and it can be theirs again
        change(id, |e| e.suggest("Presupuesto")).unwrap();
        change(id, Entry::take_back).unwrap();
        is("Lo mío", Named::User, false);
        change("gone", |e| e.suggest("x")).unwrap();
    }
}
