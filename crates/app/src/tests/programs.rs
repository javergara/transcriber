//! What the app does when a program asks for something, through the API or MCP.
use super::actions::{document, keep_with_voices, open, place, remove_models, silence, until};
use super::*;
use crate::document::Phase;
use std::path::PathBuf;
use transcriber_api::ops::{Job, JobState, Recording};
use transcriber_api::{Answer, Reply};
use transcriber_engine::models::{DEFAULT, VOICE};
use transcriber_engine::session;

impl Screen<'_> {
    /// Asks as a program would, and gives what it's told: these are answered at once.
    fn told<T>(&mut self, call: impl FnOnce(Reply<T>) -> Call) -> Answer<T> {
        let (reply, mut answer) = tokio::sync::oneshot::channel();
        self.app(|this, window, cx| this.answer(call(reply), window, cx));
        answer.try_recv().expect("an answer")
    }

    fn transcribe(&mut self, path: &Path, language: Option<&str>) -> Answer<Job> {
        let (path, language) = (path.to_owned(), language.map(Into::into));
        self.told(|reply| Call::Transcribe { path, language, client: "Claude".into(), reply })
    }

    fn job(&mut self, id: &str) -> Answer<Job> {
        self.told(|reply| Call::Job { id: id.into(), reply })
    }

    fn cancel(&mut self, id: &str) -> Answer<Job> {
        self.told(|reply| Call::CancelJob { id: id.into(), reply })
    }

    fn name_speaker(&mut self, id: &str, speaker: usize, name: &str) -> Answer<()> {
        self.told(|reply| Call::NameSpeaker { id: id.into(), speaker, name: name.into(), reply })
    }

    fn rename(&mut self, id: &str, title: &str) -> Answer<()> {
        self.told(|reply| Call::Rename { id: id.into(), title: title.into(), reply })
    }

    fn stop_recording(&mut self) -> Answer<Recording> {
        self.told(|reply| Call::StopRecording { reply })
    }

    /// What a job is transcribing.
    fn document_of(&mut self, job: &Job) -> Entity<Document> {
        self.app(|this, _, _| this.jobs.iter().find(|j| j.0 == job.id).unwrap().1.clone())
    }

    fn running(&mut self) -> usize {
        self.app(|this, _, _| this.running.len())
    }

    /// Starts a job and leaves it as it would be with a model that works: half done.
    fn half_done(&mut self, path: &Path) -> (Job, Entity<Document>) {
        let job = self.transcribe(path, None).unwrap();
        let document = self.document_of(&job);
        until(self, "there's no model to load", |s| s.running() == 0);
        self.app(|this, _, cx| {
            document.update(cx, |d, _| {
                (d.phase, d.problem) = (Phase::Running, None);
                d.shared.edit(|t| (t.segments, t.progress) = (said("hola"), Some(0.5)));
            });
            this.running.push(document.clone());
        });
        self.settle();
        (job, document)
    }
}

/// As the thread that transcribes leaves it when it ends.
fn end(s: &mut Screen, document: &Entity<Document>, error: Option<&str>) {
    let shared = s.with(|_, cx| document.read(cx).shared.clone());
    shared.edit(|t| (t.progress, t.finished, t.error) = (None, true, error.map(Into::into)));
    s.settle();
}

fn status<T>(answer: Answer<T>) -> Option<u16> {
    answer.err().map(|r| r.status)
}

fn place_models() {
    place(DEFAULT);
    place(VOICE);
}

/// A folder with a file to transcribe.
fn file() -> (tempfile::TempDir, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("nota.wav");
    silence(&path);
    (home, path)
}

fn said(text: &str) -> Vec<Segment> {
    vec![Segment { start: 0.0, end: 1.0, text: text.into(), words: vec![Word::new(text, 0.0, 1.0)], language: None }]
}

/// Keeps a file's transcript, as if the app had made it before, and gives its id.
fn keep_file(s: &mut Screen, path: &Path, complete: bool) -> String {
    let entry = s.with(|_, cx| {
        let s = settings::get(cx);
        Entry::for_file(path, &s.model().id, &s.options).unwrap()
    });
    let id = entry.id.clone();
    let contents = Contents { segments: said("ya"), ..Default::default() };
    history::save(Entry { complete, chunks: 1, ..entry }, &contents).unwrap();
    id
}

/// A recording as it looks while it gets ready: nothing is listened to.
fn recording(s: &mut Screen, client: Option<&str>) -> Entity<Document> {
    s.app(|this, window, cx| {
        let entry = Entry::for_live("En vivo".into(), Kind::Microphone, "m");
        let document = cx.new(|cx| Document::open(entry, cx));
        document.update(cx, |d, _| (d.phase, d.client) = (Phase::Busy("…"), client.map(Into::into)));
        this.watch(&document, window, cx);
        this.running.push(document.clone());
        document
    })
}

// ---- transcribing files

#[gpui_kit::test]
fn a_file_that_cant_be_transcribed_is_refused_saying_why(cx: &mut TestAppContext) {
    let _turn = library();
    let (home, path) = file();
    let mut s = Screen::open(cx, true);
    remove_models();
    assert_eq!(status(s.transcribe(&path, None)), Some(409));
    place_models();
    // a language that exists, but not for this model
    assert!(transcriber_core::language::name("bo").is_some());
    assert_eq!(status(s.transcribe(&path, Some("bo"))), Some(400));
    assert_eq!(status(s.transcribe(&home.path().join("no.wav"), None)), Some(400));
    assert_eq!(status(s.transcribe(home.path(), None)), Some(400));
    // and nothing was left half started
    assert!(s.app(|this, _, _| this.running.is_empty() && this.jobs.is_empty()));
}

#[gpui_kit::test]
fn a_file_done_before_isnt_done_again(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    let id = keep_file(&mut s, &path, true);
    let job = s.transcribe(&path, None).unwrap();
    let done = Job { id: job.id.clone(), state: JobState::Done, progress: 1.0, transcript_id: Some(id), error: None };
    assert_eq!((&job, s.running()), (&done, 0));
    s.settle();
    assert_eq!(s.job(&job.id), Ok(done.clone()));
    // cancelling what is done changes nothing
    assert_eq!(s.cancel(&job.id), Ok(done));
    // in another language it's another transcript, to be made
    let other = s.transcribe(&path, Some("es")).unwrap();
    assert_eq!((other.state, s.running()), (JobState::Running, 1));
}

#[gpui_kit::test]
fn a_file_asked_for_twice_is_transcribed_once(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    let (one, two) = (s.transcribe(&path, None).unwrap(), s.transcribe(&path, None).unwrap());
    assert_ne!(one.id, two.id);
    assert_eq!((one.state, two.state, s.running()), (JobState::Running, JobState::Running, 1));
    let document = s.document_of(&one);
    assert_eq!(s.document_of(&two), document);
    // it's known who asked, and what the user was looking at stays
    assert_eq!(s.with(|_, cx| document.read(cx).client.clone()).as_deref(), Some("Claude"));
    assert_eq!(s.shown(), None);
}

#[gpui_kit::test]
fn an_unfinished_file_goes_on_even_if_the_user_has_it_open(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    let id = keep_file(&mut s, &path, false);
    for opened in [false, true] {
        if opened {
            open(&mut s, &id);
        }
        let job = s.transcribe(&path, None).unwrap();
        assert_eq!((job.state, s.running()), (JobState::Running, 1), "open: {opened}");
        // from where it was left
        let document = s.document_of(&job);
        let words = s.with(|_, cx| document.read(cx).shared.read().segments[0].text.clone());
        assert_eq!((s.with(|_, cx| document.read(cx).entry.id.clone()), words.as_str()), (id.clone(), "ya"));
        // and the user sees how it goes, if it was on screen
        assert_eq!(s.app(|this, _, _| this.current.as_ref() == Some(&document)), opened);
        until(&mut s, "there's no model to load", |s| s.running() == 0);
    }
}

// ---- how they go

#[gpui_kit::test]
fn a_job_says_how_far_it_is_and_when_its_done(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    let (job, document) = s.half_done(&path);
    // there are words already, but it isn't given as something to read until it ends
    let now = s.job(&job.id).unwrap();
    assert_eq!((now.state, now.progress, now.transcript_id), (JobState::Running, 0.5, None));

    end(&mut s, &document, None);
    let now = s.job(&job.id).unwrap();
    let id = s.with(|_, cx| document.read(cx).entry.id.clone());
    assert_eq!((now.state, now.progress, now.transcript_id, now.error), (JobState::Done, 1.0, Some(id.clone()), None));
    until(&mut s, "it's kept", |_| history::find(&id).is_some_and(|e| e.complete));
}

#[gpui_kit::test]
fn a_job_that_fails_says_why(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models(); // they can't be loaded
    let mut s = Screen::open(cx, true);
    let job = s.transcribe(&path, None).unwrap();
    assert_eq!((job.state, &job.error), (JobState::Running, &None));
    until(&mut s, "it fails", |s| s.running() == 0);
    let document = s.document_of(&job);
    let problem = s.with(|_, cx| document.read(cx).problem.clone()).unwrap();
    let now = s.job(&job.id).unwrap();
    assert_eq!((now.state, now.transcript_id), (JobState::Failed, None)); // nothing to read
    assert!(!problem.text.is_empty() && now.error.as_deref() == Some(&*problem.text));

    // halfway: what was done can be read
    let (job, document) = s.half_done(&path);
    end(&mut s, &document, Some("se acabó la memoria"));
    let now = s.job(&job.id).unwrap();
    assert_eq!((now.state, now.error.as_deref()), (JobState::Failed, Some("se acabó la memoria")));
    assert!(now.transcript_id.is_some());
}

#[gpui_kit::test]
fn a_cancelled_job_keeps_what_was_done(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    // before it begins: it ends there, and stays so
    let job = s.transcribe(&path, None).unwrap();
    let now = s.cancel(&job.id).unwrap();
    assert_eq!((now.state, now.transcript_id), (JobState::Cancelled, None));
    until(&mut s, "nothing is under way", |s| s.running() == 0);
    s.settle();
    assert_eq!(s.job(&job.id).unwrap().state, JobState::Cancelled);

    // halfway: it ends when the piece under way does
    let (job, document) = s.half_done(&path);
    assert_eq!(s.cancel(&job.id).unwrap().state, JobState::Running);
    end(&mut s, &document, None);
    let now = s.job(&job.id).unwrap();
    let id = now.transcript_id.unwrap();
    assert_eq!((now.state, now.error), (JobState::Cancelled, None));
    until(&mut s, "it's kept", |_| history::find(&id).is_some());
    let kept = history::find(&id).unwrap();
    assert_eq!((kept.complete, kept.load().segments[0].text.as_str()), (false, "hola"));
}

#[gpui_kit::test]
fn only_the_latest_jobs_are_remembered(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    assert_eq!((status(s.job("job-1")), status(s.cancel("job-1"))), (Some(404), Some(404)));
    let id = keep_file(&mut s, &path, true);
    open(&mut s, &id);
    let jobs: Vec<_> = (0..51).map(|_| s.transcribe(&path, None).unwrap().id).collect();
    assert_eq!((status(s.job(&jobs[0])), status(s.cancel(&jobs[0]))), (Some(404), Some(404)));
    for id in &jobs[1..] {
        assert_eq!(s.job(id).unwrap().id, *id);
    }
}

// ---- transcripts

#[gpui_kit::test]
fn a_speaker_is_named_whether_its_transcript_is_open_or_not(cx: &mut TestAppContext) {
    let _turn = library();
    let mut s = Screen::open(cx, true);
    let names = |id: &str| {
        let speakers = history::find(id).unwrap().load().speakers;
        [0, 1].map(|i| speakers.get(i).unwrap().name.clone())
    };
    for opened in [false, true] {
        let _ = std::fs::remove_file(transcriber_engine::files::folder().join("voices.json"));
        keep_with_voices("a");
        if opened {
            open(&mut s, "a");
        }
        assert_eq!(status(s.name_speaker("a", 2, "Ana")), Some(404));
        assert!(session::load_voices().people.is_empty());
        assert_eq!(s.name_speaker("a", 1, "Ana"), Ok(()));
        until(&mut s, "it's kept", |_| names("a") == [None, Some("Ana".into())]);
        assert_eq!(history::find("a").unwrap().load().segments.len(), 2);
        // to know her next time, by her voice and not the other's
        let people = session::load_voices().people;
        assert_eq!((people.len(), people[0].name.as_str()), (1, "Ana"));
        assert!(people[0].prints[0].print[1] > 0.9, "open: {opened}");
    }
    // and it's seen where it's open
    let document = document(&mut s);
    assert_eq!(s.with(|_, cx| crate::transcript::name(&document.read(cx).shared.read(), 1)), "Ana");
    assert_eq!(status(s.name_speaker("b", 0, "Ana")), Some(404));
}

#[gpui_kit::test]
fn a_transcript_is_renamed_whether_its_open_or_not(cx: &mut TestAppContext) {
    let _turn = library();
    keep("a", "Reunión", "el presupuesto sube.", 10);
    let mut s = Screen::open(cx, true);
    assert_eq!(s.rename("a", "Presupuesto"), Ok(()));
    s.settle();
    assert_eq!((s.titles(), history::find("a").unwrap().name.as_str()), (vec!["Presupuesto".into()], "Presupuesto"));
    open(&mut s, "a");
    assert_eq!(s.rename("a", "Gastos"), Ok(()));
    assert_eq!(s.shown().as_deref(), Some("Gastos"));
    until(&mut s, "it's kept", |s| history::find("a").unwrap().name == "Gastos" && s.titles() == ["Gastos"]);
}

#[gpui_kit::test]
fn an_unfinished_transcript_stays_so_when_its_changed(cx: &mut TestAppContext) {
    let _turn = library();
    keep_with_voices("a");
    let entry = history::find("a").unwrap();
    let contents = entry.load();
    history::save(Entry { complete: false, ..entry }, &contents).unwrap();
    let mut s = Screen::open(cx, true);
    for opened in [false, true] {
        if opened {
            open(&mut s, "a");
        }
        let name = format!("Ana {opened}");
        s.name_speaker("a", 0, &name).unwrap();
        s.rename("a", &name).unwrap();
        until(&mut s, "it's kept", |_| {
            let kept = history::find("a").unwrap();
            kept.name == name && kept.load().speakers.get(0).unwrap().name.as_deref() == Some(&name)
        });
        assert!(!history::find("a").unwrap().complete, "open: {opened}");
    }
}

// ---- recordings

#[gpui_kit::test]
fn a_program_stops_only_what_a_program_started(cx: &mut TestAppContext) {
    let _turn = library();
    let (_home, path) = file();
    place_models();
    let mut s = Screen::open(cx, true);
    assert_eq!(status(s.stop_recording()), Some(404));
    // the user's own goes on, even while a file is transcribed for a program
    let own = recording(&mut s, None);
    s.transcribe(&path, None).unwrap();
    assert_eq!((status(s.stop_recording()), s.running()), (Some(404), 2));
    assert!(s.with(|_, cx| own.read(cx).is_running()));

    s.app(|this, _, _| this.running.clear());
    let theirs = recording(&mut s, Some("Claude"));
    let id = s.with(|_, cx| theirs.read(cx).entry.id.clone());
    assert_eq!(s.stop_recording(), Ok(Recording { transcript_id: id, recording: false }));
    assert!(s.with(|_, cx| !theirs.read(cx).is_running()) && s.running() == 0);
    assert_eq!(status(s.stop_recording()), Some(404));
}

// ---- folders

#[gpui_kit::test]
fn a_transcript_is_put_in_a_folder_and_seen_there(cx: &mut TestAppContext) {
    let _turn = library();
    keep("a", "Reunión", "el presupuesto sube.", 10);
    let work = history::create_folder("Trabajo").unwrap();
    let mut s = Screen::open(cx, true);
    let put = |s: &mut Screen, id: &str, folder: Option<&str>| {
        let (id, folder) = (id.to_owned(), folder.map(Into::into));
        let answer = s.told(|reply| Call::Move { id, folder, reply });
        s.settle();
        answer
    };
    let shown = |s: &mut Screen| s.app(|this, _, _| this.entries[0].folder.clone());
    for opened in [false, true] {
        if opened {
            open(&mut s, "a");
        }
        assert_eq!(put(&mut s, "a", Some(&work.id)), Ok(()));
        assert_eq!((history::find("a").unwrap().folder, shown(&mut s)), (Some(work.id.clone()), Some(work.id.clone())));
        assert_eq!(put(&mut s, "a", None), Ok(()));
        assert_eq!((history::find("a").unwrap().folder, shown(&mut s)), (None, None));
    }
    // one deleted meanwhile: whoever asked is told, and not the user
    assert_eq!(status(put(&mut s, "a", Some("gone"))), Some(404));
    assert!(s.app(|this, _, _| this.error.is_none()));
}
