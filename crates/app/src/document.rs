//! One transcript: being made, or opened from the library. Each has its own sound, place and speakers.
use crate::hub::hub;
use crate::i18n::tr;
use crate::settings;
use crate::transcript::{self, Selection, Shown};
use crate::translation::Translation;
use crate::ui::document::Titling;
use gpui_kit::*;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use transcriber_audio::apps::{self, Target};
use transcriber_audio::call::{self, Caller, Voice};
use transcriber_audio::tab::TabCapture;
use transcriber_audio::{media, mic, player::Player};
use transcriber_core::loudness::{Loudness, STEP};
use transcriber_core::types::Segment;
use transcriber_core::{export, samples, seconds, silence};
use transcriber_engine::history::{self, Contents, Entry, Kind};
use transcriber_engine::session::{self, Heard, Models, Shared};

const TICK: Duration = Duration::from_millis(66);
/// Saves under way.
static SAVING: AtomicUsize = AtomicUsize::new(0);
const KEEP_EVERY: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    Idle,
    /// Getting ready: what is being done.
    Busy(&'static str),
    Running,
}

/// Something that went wrong, and what can be done about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub text: SharedString,
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fix {
    MicrophonePermission,
    AudioPermission,
    Models,
}

/// Where the sound comes from.
pub enum Sound {
    Microphone(Option<String>),
    App(Target),
    Tab(TabCapture, Receiver<Vec<f32>>),
    File(PathBuf),
}

/// A capture lives on its transcription's thread, and stops when dropped there.
enum Capture {
    Microphone(#[allow(dead_code)] mic::MicCapture),
    App(#[allow(dead_code)] apps::AppCapture),
    Tab(#[allow(dead_code)] TabCapture),
}

/// A file being transcribed as it plays.
struct Feed {
    audio: Arc<Vec<f32>>,
    sent: usize,
    to: Sender<Heard>,
}

/// Waits for what is being saved, before the app ends.
pub fn finish_saving() {
    let since = Instant::now();
    while SAVING.load(SeqCst) > 0 && since.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub enum Event {
    /// What the library shows of it has changed.
    Kept,
    Finished,
    /// The user asks about a speaker.
    Who(usize),
}

pub struct Document {
    pub entry: Entry,
    pub phase: Phase,
    pub problem: Option<Problem>,
    pub shared: Arc<Shared>,
    pub player: Option<Player>,
    pub position: f64,
    /// Where to stop playing, for a clip.
    pub until: Option<f64>,
    pub shown: Shown,
    /// Who speaks when, for the overview: start, end, whose colour.
    pub spans: Rc<Vec<(f64, f64, usize)>>,
    /// The pauses shortened in playback.
    pub cuts: Rc<Vec<silence::Span>>,
    pub translation: Translation,
    pub selection: Option<Selection>,
    pub pressed: Option<(f64, f64)>,
    pub last_word: Option<(f64, f64)>,
    pub seek_when_ready: Option<f64>,
    /// The user's own voice, when it records a call.
    pub voice: Arc<Voice>,
    /// The program that asked for it, if it wasn't the user.
    pub client: Option<String>,
    /// Shown alone over the whole screen.
    pub full: bool,
    /// Whether the sidebar and the details are beside it.
    pub sides: (bool, bool),
    pub titling: Option<Titling>,
    /// Stopped before the end.
    stopped: bool,
    kept: u64,
    last_kept: Instant,
    seen: u64,
    feed: Option<Feed>,
}

impl EventEmitter<Event> for Document {}

impl Document {
    fn new(entry: Entry, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            while let Ok(wait) = this.update(cx, |this, cx| this.tick(cx)) {
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
        let shared = Arc::new(Shared::default());
        shared.edit(|t| t.voices = session::load_voices());
        Self {
            entry,
            phase: Phase::Idle,
            problem: None,
            kept: shared.version(),
            shared,
            player: None,
            position: 0.0,
            until: None,
            shown: Shown::new(),
            spans: Rc::default(),
            cuts: Rc::default(),
            translation: Translation::default(),
            selection: None,
            pressed: None,
            last_word: None,
            seek_when_ready: None,
            voice: Voice::new(settings::get(cx).my_voice),
            client: None,
            full: false,
            sides: (true, false),
            titling: None,
            stopped: false,
            last_kept: Instant::now(),
            seen: u64::MAX,
            feed: None,
        }
    }

    /// Starts transcribing something new, or goes on with what was interrupted.
    ///
    /// `along`: a file as it plays. `language`: instead of the one in the settings.
    pub fn start(entry: Entry, sound: Sound, along: bool, language: Option<String>, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(entry, cx);
        let ahead = matches!(sound, Sound::File(_)) && !along;
        if ahead && this.entry.chunks > 0 {
            let kept = this.entry.load();
            let chunks = this.entry.chunks;
            this.shared.edit(|t| (t.segments, t.speakers, t.chunks) = (kept.segments, kept.speakers, chunks));
        } else {
            this.entry.chunks = 0;
        }
        this.entry.complete = false;
        // a file read ahead is read from its start; anything live, where it is now
        this.shown.list.set_follow_mode(if ahead { FollowMode::Normal } else { FollowMode::Tail });
        this.phase = Phase::Busy(tr("Cargando el modelo…", "Loading the model…"));
        let load = hub(cx).update(cx, |hub, cx| hub.load(cx));
        cx.spawn(async move |this, cx| {
            let models = load.await;
            let _ = this.update(cx, |this, cx| {
                if matches!(this.phase, Phase::Idle) {
                    return; // given up meanwhile
                }
                match models {
                    Ok(mut models) => {
                        models.options.language = language.or(models.options.language);
                        this.begin(models, sound, along, cx);
                    }
                    Err(e) => this.fail(e, Some(Fix::Models), cx),
                }
            });
        })
        .detach();
        this
    }

    /// Opens a transcript that was kept, and its sound if it's still there.
    pub fn open(entry: Entry, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(entry, cx);
        let Contents { segments, speakers } = this.entry.load();
        let chunks = this.entry.chunks;
        this.shared.edit(|t| {
            (t.segments, t.speakers, t.chunks, t.finished) = (segments, speakers, chunks, true);
        });
        this.kept = this.shared.version();
        this.stopped = !this.entry.complete; // changing it doesn't finish it
        this.shown.list.set_follow_mode(FollowMode::Normal);
        let Some(path) = this.entry.audio.clone().filter(|p| p.is_file()) else {
            let text = tr(
                "El audio original ya no está en su sitio, así que no se puede reproducir.",
                "The original audio is no longer where it was, so it can't be played.",
            );
            this.problem = Some(Problem { text: text.into(), fix: None });
            return this;
        };
        this.set_player(&path, cx);
        let shared = this.shared.clone();
        let decode = cx.background_spawn(async move { media::decode(&path, |_, _| true) });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(audio) => {
                    let clean = this.kept == shared.version();
                    shared.edit(|t| {
                        t.loudness = Loudness::of(&audio);
                        t.audio = audio;
                    });
                    if clean {
                        this.kept = shared.version(); // nothing to save
                    }
                }
                Err(e) => this.fail(e, None, cx),
            });
        })
        .detach();
        this
    }

    pub fn is_running(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub fn is_live(&self) -> bool {
        !matches!(self.entry.kind, Kind::File | Kind::Podcast)
    }

    fn begin(&mut self, models: Models, sound: Sound, along: bool, cx: &mut Context<Self>) {
        let (to, audio) = channel();
        let sink = Box::new(move |pcm| drop(to.send(pcm)));
        let (names, chosen) = (settings::get(cx).names(), settings::get(cx).microphone.clone());
        let voice = self.voice.clone();
        // what an app plays, with the user's voice while it's in a call
        let both = move |audio, caller| call::join(audio, caller, chosen, voice);
        let (capture, audio, fix) = match sound {
            Sound::File(path) => return self.read(models, path, along, cx),
            Sound::Tab(capture, audio) => (Ok(Capture::Tab(capture)), both(audio, Caller::Browser), None),
            Sound::App(target) => {
                let caller = Caller::from(&target);
                let capture = apps::capture(target, sink).map(Capture::App);
                (capture, both(audio, caller), Some(Fix::AudioPermission))
            }
            Sound::Microphone(id) => {
                let (to, alone) = channel();
                let sink = Box::new(move |pcm| drop(to.send((pcm, vec![]))));
                let capture = mic::capture(id.as_deref(), sink).map(Capture::Microphone);
                (capture, alone, Some(Fix::MicrophonePermission))
            }
        };
        match capture {
            Ok(capture) => {
                let shared = self.shared.clone();
                std::thread::spawn(move || session::listen(models, audio, Some(capture), &names, &shared));
                self.phase = Phase::Running;
                cx.notify();
            }
            Err(e) => self.fail(e.context(tr("No se pudo capturar el audio", "Couldn't capture the audio")), fix, cx),
        }
    }

    fn read(&mut self, models: Models, path: PathBuf, along: bool, cx: &mut Context<Self>) {
        self.phase = Phase::Busy(tr("Leyendo el archivo…", "Reading the file…"));
        let (shared, from) = (self.shared.clone(), path.clone());
        let decode = cx.background_spawn(async move { media::decode(&from, |_, _| true) });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |this, cx| {
                if matches!(this.phase, Phase::Idle) {
                    return;
                }
                let audio = match result {
                    Ok(audio) => audio,
                    Err(e) => return this.fail(e, None, cx),
                };
                this.set_player(&path, cx);
                this.phase = Phase::Running;
                if along {
                    let (to, from) = channel();
                    this.feed = Some(Feed { audio: Arc::new(audio), sent: 0, to });
                    let names = settings::get(cx).names();
                    std::thread::spawn(move || session::listen(models, from, None::<()>, &names, &shared));
                    if let Some(p) = &mut this.player {
                        p.play();
                    }
                } else {
                    shared.edit(|t| {
                        t.loudness = Loudness::of(&audio);
                        t.audio = audio;
                        t.progress = Some(0.0);
                    });
                    std::thread::spawn(move || session::run_ahead(models, &shared));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn fail(&mut self, e: anyhow::Error, fix: Option<Fix>, cx: &mut Context<Self>) {
        self.phase = Phase::Idle;
        self.problem = Some(Problem { text: format!("{e:#}").into(), fix });
        cx.emit(Event::Finished);
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.shared.stop();
        self.stopped |= self.is_running() && !self.is_live();
        self.feed = None;
        if let Some(p) = &mut self.player {
            p.pause();
        }
        if matches!(self.phase, Phase::Busy(_)) {
            self.phase = Phase::Idle;
            cx.emit(Event::Finished);
        }
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let mut wait = TICK;
        if let Some(p) = self.player.as_mut().filter(|p| p.is_playing()) {
            let position = p.position();
            let end =
                self.feed.as_ref().map_or_else(|| self.shared.read().loudness.duration(), |f| seconds(f.audio.len()));
            let clip_over = self.until.is_some_and(|u| position >= u);
            if (position >= end - 0.05 && end > 0.0) || clip_over {
                p.pause();
                self.until = None;
            }
            if position != self.position {
                self.position = position;
                if self.feed.is_none() {
                    self.shown.reveal(position);
                    wait = self.skip_pauses(position, cx);
                }
                cx.notify();
            }
        }
        if let Some(feed) = &mut self.feed {
            let due = samples(self.position).min(feed.audio.len());
            if due > feed.sent {
                let _ = feed.to.send((feed.audio[feed.sent..due].to_vec(), vec![]));
                feed.sent = due;
            }
            if feed.sent + samples(0.1) >= feed.audio.len() {
                let _ = feed.to.send((feed.audio[feed.sent..].to_vec(), vec![]));
                self.feed = None; // the sender goes: the audio is over
            }
        }
        self.keep_translating(cx);
        let version = self.shared.version();
        if version != self.seen {
            self.seen = version;
            self.refresh(cx);
        }
        if self.kept != version && self.last_kept.elapsed() > KEEP_EVERY {
            self.keep(cx);
        }
        wait
    }

    /// Hurries through the pauses; returns how soon to look again.
    fn skip_pauses(&mut self, position: f64, cx: &App) -> Duration {
        let Some(p) = self.player.as_mut().filter(|_| settings::get(cx).skip_pauses) else { return TICK };
        let left = match silence::step(&self.cuts, position) {
            silence::Step::Jump(to) => {
                p.seek(to);
                return TICK;
            }
            silence::Step::Fast(left) => {
                p.hurry(silence::FAST);
                Some(left / f64::from(silence::FAST))
            }
            silence::Step::Normal(left) => {
                p.hurry(1.0);
                left
            }
        };
        let left = left.map_or(TICK, |s| Duration::from_secs_f64(s / f64::from(p.speed())));
        left.clamp(Duration::from_millis(10), TICK)
    }

    pub fn toggle_pauses(&mut self, cx: &mut Context<Self>) {
        settings::change(cx, |s| s.skip_pauses = !s.skip_pauses);
        self.find_pauses(cx);
        if let Some(p) = &mut self.player {
            p.hurry(1.0);
        }
        cx.notify();
    }

    fn find_pauses(&mut self, cx: &App) {
        let t = self.shared.read();
        let cuts = if settings::get(cx).skip_pauses {
            let mut words: Vec<_> = t.segments.iter().flat_map(|s| &s.words).collect();
            words.sort_by(|a, b| a.start.total_cmp(&b.start)); // two people can speak at once
            silence::clear_of_words(&silence::find(t.loudness.frames(), STEP), words.into_iter())
        } else {
            vec![]
        };
        self.cuts = Rc::new(cuts);
    }

    /// Takes in what changed in the transcript.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (spans, finished, error) = {
            let t = self.shared.read();
            let groups = export::paragraphs(&t.segments, |s| t.speakers.behind(s));
            let span = |p: &export::Paragraph| Some((p.words[0].start, p.words.last()?.end, p.speaker?));
            self.entry.language = t.segments.iter().find_map(|s| s.language.clone());
            (groups.iter().filter_map(span).collect(), t.finished, t.error.clone())
        };
        self.spans = Rc::new(spans);
        if finished && self.phase == Phase::Running {
            self.phase = Phase::Idle;
            if let Some(e) = error {
                self.problem = Some(Problem { text: e.into(), fix: None });
            }
            let t = self.shared.read();
            self.entry.speed = (t.busy > 0.0).then(|| t.done / t.busy);
            drop(t);
            if let Some(path) = self.player.is_none().then(|| self.save_recording()).flatten() {
                self.set_player(&path, cx);
            }
            self.keep(cx);
            cx.emit(Event::Finished);
        }
        if !self.is_running() {
            self.find_pauses(cx);
            let ready = self.player.is_some() && self.shared.read().loudness.duration() > 0.0;
            if let Some(at) = self.seek_when_ready.take_if(|_| ready) {
                self.seek(at, cx);
                self.shown.reveal(at);
            }
        }
        self.translate(cx);
        cx.notify();
    }

    // ---- keeping it

    /// Writes down live audio, to play it back.
    fn save_recording(&mut self) -> Option<PathBuf> {
        if self.entry.audio.is_some() || !self.is_live() {
            return None;
        }
        let path = self.entry.recording();
        let t = self.shared.read();
        if t.segments.is_empty() {
            return None; // nothing was said: nothing to keep
        }
        std::fs::create_dir_all(path.parent()?).ok()?;
        match session::write_wav(&path, &t.audio) {
            Ok(()) => self.entry.audio = Some(path),
            Err(e) => eprintln!("couldn't keep the recording: {e:#}"),
        }
        self.entry.audio.clone()
    }

    /// The transcript as it is now, to be saved; `None` if there's nothing.
    fn contents(&mut self) -> Option<(Entry, Contents)> {
        let t = self.shared.read();
        if t.segments.is_empty() {
            return None;
        }
        self.entry.complete = t.finished && t.error.is_none() && !self.stopped;
        self.entry.chunks = t.chunks;
        if t.loudness.duration() > 0.0 {
            self.entry.duration = t.loudness.duration();
        }
        Some((self.entry.clone(), Contents { segments: t.segments.clone(), speakers: t.speakers.clone() }))
    }

    pub fn keep(&mut self, cx: &mut Context<Self>) {
        (self.kept, self.last_kept) = (self.shared.version(), Instant::now());
        let Some((entry, contents)) = self.contents() else { return };
        SAVING.fetch_add(1, SeqCst);
        let save = cx.background_spawn(async move {
            let saved = history::save(entry, &contents);
            SAVING.fetch_sub(1, SeqCst);
            saved
        });
        cx.spawn(async move |this, cx| {
            let result = save.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = result {
                    let text = format!("{}: {e:#}", tr("No se pudo guardar", "Couldn't save it"));
                    this.problem = Some(Problem { text: text.into(), fix: None });
                }
                cx.emit(Event::Kept);
            });
        })
        .detach();
    }

    pub fn keep_if_changed(&mut self, cx: &mut Context<Self>) {
        if self.kept != self.shared.version() {
            self.keep(cx);
        }
    }

    /// Gives it up for good: nothing more of it is kept.
    pub fn discard(&mut self, cx: &mut Context<Self>) {
        self.shared.cancel();
        self.shared = Arc::new(Shared::default());
        (self.feed, self.player, self.phase) = (None, None, Phase::Idle);
        self.kept = self.shared.version();
        cx.notify();
    }

    /// Before the app quits: what was heard is kept even if it wasn't stopped first.
    pub fn keep_at_once(&mut self) {
        self.shared.stop();
        self.stopped |= self.is_running() && !self.is_live();
        self.save_recording();
        if (self.kept != self.shared.version() || self.is_running())
            && let Some((entry, contents)) = self.contents()
            && let Err(e) = history::save(entry, &contents)
        {
            eprintln!("couldn't keep the transcript: {e:#}");
        }
    }

    pub fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if !name.is_empty() && name != self.entry.name {
            self.entry.name = name.into();
            self.keep(cx);
            cx.notify();
        }
    }

    // ---- playing

    fn set_player(&mut self, path: &Path, cx: &App) {
        self.position = 0.0;
        self.player = Player::open(path);
        if let Some(p) = &mut self.player {
            p.set_speed(settings::get(cx).speed);
        }
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let end = self.shared.read().loudness.duration();
        if let Some(p) = &mut self.player {
            if p.is_playing() {
                p.pause();
            } else {
                if self.feed.is_none() && self.position >= end - 0.1 {
                    p.seek(0.0);
                    self.position = 0.0;
                }
                p.play();
            }
        }
        cx.notify();
    }

    pub fn seek(&mut self, to: f64, cx: &mut Context<Self>) {
        self.until = None;
        if self.feed.is_some() {
            return; // what is played is what is being heard
        }
        if let Some(p) = &mut self.player {
            let to = to.max(0.0);
            p.seek(to);
            self.position = to;
            cx.notify();
        }
    }

    /// Plays a stretch and stops.
    pub fn play_span(&mut self, start: f64, end: f64, cx: &mut Context<Self>) {
        self.seek(start, cx);
        self.until = Some(end);
        if let Some(p) = &mut self.player {
            p.play();
        }
    }

    pub fn set_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.player {
            p.set_speed(speed);
        }
        settings::change(cx, |s| s.speed = speed);
    }

    // ---- what comes out

    fn segments(&self) -> Vec<Segment> {
        let t = self.shared.read();
        let mut segments = t.segments.clone();
        for w in segments.iter_mut().flat_map(|s| &mut s.words) {
            w.speaker = w.speaker.map(|s| t.speakers.person(s));
        }
        segments
    }

    pub fn copy(&self, cx: &mut Context<Self>) {
        let text = {
            let t = self.shared.read();
            export::text(&t.segments, |i| t.speakers.person(i), |i| transcript::name(&t, i))
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub fn export(&self, extension: &'static str, cx: &mut Context<Self>) {
        let segments = self.segments();
        let contents = {
            let t = self.shared.read();
            match extension {
                "srt" => export::srt(&segments),
                "txt" => export::text(&t.segments, |i| t.speakers.person(i), |i| transcript::name(&t, i)),
                _ => {
                    let names: Vec<_> = t.speakers.iter().map(|(i, _)| (i, transcript::name(&t, i))).collect();
                    export::json(&segments, &names)
                }
            }
        };
        let name = format!("{}.{extension}", self.entry.name.replace(['/', ':'], "-"));
        let folder = std::env::home_dir().unwrap_or_default().join("Documents");
        let chosen = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = chosen.await
                && let Err(e) = std::fs::write(&path, contents)
            {
                let _ = this.update(cx, |this, cx| {
                    this.problem = Some(Problem { text: format!("{}: {e}", path.display()).into(), fix: None });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Says who said the words between two times.
    pub fn give(&mut self, span: (f64, f64), to: Option<usize>, cx: &mut Context<Self>) {
        self.selection = None;
        let (shared, voice) = (self.shared.clone(), hub(cx).read(cx).voice());
        cx.background_spawn(async move {
            if let Err(e) = shared.give(span, to, voice.as_deref()) {
                eprintln!("couldn't take the voice print: {e:#}");
            }
        })
        .detach();
        cx.notify();
    }
}
