//! A transcription in progress: audio in, a transcript that the UI reads as it grows.
use crate::files;
use crate::recogniser::{Options, Recognise, Stages, VoicePrinter};
use anyhow::Result;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use transcriber_core::live::Live;
use transcriber_core::loudness::Loudness;
use transcriber_core::speakers::{Speakers, Voices, phrases};
use transcriber_core::types::Segment;
use transcriber_core::{call, chunker, samples, seconds};

const VOICES: &str = "voices.json";

#[derive(Default)]
pub struct Transcript {
    pub segments: Vec<Segment>,
    /// Heard but not committed: may still change.
    pub pending: Vec<Segment>,
    pub speakers: Speakers,
    pub voices: Voices,
    pub audio: Vec<f32>,
    pub loudness: Loudness,
    /// Something other than digital silence has arrived.
    pub any_sound: bool,
    /// Pieces of a recording already transcribed (when running ahead).
    pub chunks: usize,
    /// How far into a recording the transcription is, 0..1 (when running ahead).
    pub progress: Option<f32>,
    /// Seconds the model has worked, and seconds of audio it committed.
    pub busy: f64,
    pub stages: Stages,
    pub done: f64,
    pub finished: bool,
    pub error: Option<String>,
}

/// Shared between the transcribing thread and the UI.
#[derive(Default)]
pub struct Shared {
    transcript: Mutex<Transcript>,
    version: AtomicU64,
    stop: AtomicBool,
    /// Give up at once, rather than finishing what was heard.
    cancel: AtomicBool,
}

impl Shared {
    pub fn read(&self) -> MutexGuard<'_, Transcript> {
        self.transcript.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the transcript, and lets the UI know.
    pub fn edit<T>(&self, f: impl FnOnce(&mut Transcript) -> T) -> T {
        let out = f(&mut self.read());
        self.version.fetch_add(1, Relaxed);
        out
    }

    pub fn version(&self) -> u64 {
        self.version.load(Relaxed)
    }

    /// Stops listening; what was heard is still transcribed.
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
        self.stop();
    }

    /// Changes who is who, and remembers the voices.
    pub fn edit_speakers<T>(&self, f: impl FnOnce(&mut Speakers, &mut Voices) -> T) -> T {
        let (out, voices) = self.edit(|t| {
            t.voices = load_voices(); // another transcript may have changed them
            let before = t.voices.clone();
            let out = f(&mut t.speakers, &mut t.voices);
            (out, (t.voices != before).then(|| t.voices.clone()))
        });
        if let Some(voices) = voices {
            save_voices(&voices);
        }
        out
    }

    /// Gives the words between two times to another speaker (`None`: someone new), and their voice prints with them.
    pub fn give(&self, span: (f64, f64), to: Option<usize>, voice: Option<&VoicePrinter>) -> Result<()> {
        let wanted = self.edit(|t| t.speakers.give(&mut t.segments, span, to, &t.voices).1);
        let Some(voice) = voice else { return Ok(()) };
        for w in wanted {
            let print = voice.print(&sound_of(self, w.start, w.end))?;
            self.edit(|t| t.speakers.add_print(w, print, &t.voices));
        }
        Ok(())
    }
}

pub fn load_voices() -> Voices {
    files::load(VOICES)
}

pub fn save_voices(voices: &Voices) {
    if let Err(e) = files::save(VOICES, voices) {
        eprintln!("couldn't save the voices: {e:#}");
    }
}

pub struct Models {
    pub recogniser: Arc<dyn Recognise>,
    /// Tells speakers apart, if wanted.
    pub voice: Option<Arc<VoicePrinter>>,
    pub options: Options,
}

fn finish(shared: &Shared, result: Result<()>) {
    shared.edit(|t| {
        t.pending.clear();
        t.progress = None;
        t.finished = true;
        t.error = result.err().map(|e| format!("{e:#}"));
    });
}

/// What has been heard: what an app plays, or the only source there is; and, in a call, the user's own microphone for the
/// same stretch, as long as the other. It's empty when they aren't heard.
pub type Heard = (Vec<f32>, Vec<f32>);

/// How the two ends of a call are named.
#[derive(Debug, Clone)]
pub struct Names {
    pub user: String,
    /// Everyone else, when voices aren't told apart.
    pub others: String,
}

/// One end of what is heard.
#[derive(Default)]
struct End {
    live: Live,
    /// Its last stretch of sound, and where it starts: enough to take voice prints from.
    recent: Vec<f32>,
    from: usize,
    /// When something still being said was last read.
    read: u64,
    pending: Vec<Segment>,
}

/// An utterance lasts 20 s at most, and several may be waiting.
const RECENT: usize = 120 * transcriber_core::SAMPLE_RATE;

impl End {
    fn hear(&mut self, pcm: &[f32]) {
        self.live.ingest(pcm);
        self.recent.extend_from_slice(pcm);
        if self.recent.len() > 2 * RECENT {
            let old = self.recent.len() - RECENT;
            self.recent.drain(..old);
            self.from += old;
        }
    }

    fn sound(&self, start: f64, end: f64) -> Vec<f32> {
        let at = |t: f64| samples(t).saturating_sub(self.from).min(self.recent.len());
        self.recent[at(start - 0.05)..at(end + 0.05)].to_vec()
    }
}

/// Transcribes audio as it arrives, until the sender goes or it's told to stop. `capture` is kept alive meanwhile.
pub fn listen<C: 'static>(models: Models, audio: Receiver<Heard>, capture: Option<C>, names: &Names, shared: &Shared) {
    let result = listen_inner(&models, &audio, capture, names, shared);
    finish(shared, result);
}

fn listen_inner<C>(
    models: &Models,
    audio: &Receiver<Heard>,
    capture: Option<C>,
    names: &Names,
    shared: &Shared,
) -> Result<()> {
    let clock = Instant::now();
    // what the app plays, and the user, from when they're first heard
    let (mut theirs, mut mine) = (End::default(), None::<End>);
    let mut heard_so_far = 0;
    let mut turn = 0;
    let mut capture = Some(capture);
    let mut open = true;
    loop {
        let mut heard: Vec<Heard> = vec![];
        if open {
            match audio.recv_timeout(Duration::from_millis(50)) {
                Ok(pcm) => heard.push(pcm),
                Err(RecvTimeoutError::Disconnected) => open = false,
                Err(RecvTimeoutError::Timeout) => {}
            }
            heard.extend(audio.try_iter());
            if shared.stop.load(Relaxed) {
                open = false;
            }
        }
        for (others, user) in &heard {
            theirs.hear(others);
            if !user.is_empty() && mine.is_none() {
                // silence until now, so that both ends count time from the same moment
                let mut end = End { from: heard_so_far, ..Default::default() };
                end.live.skip(heard_so_far);
                mine = Some(end);
            }
            if let Some(mine) = &mut mine {
                let mut user = user.clone();
                user.resize(others.len(), 0.0);
                mine.hear(&user);
            }
            heard_so_far += others.len();
        }
        if !heard.is_empty() {
            let both: Vec<f32> = heard.iter().flat_map(mix).collect();
            shared.edit(|t| {
                t.loudness.push(&both);
                // the user's voice says nothing of whether the app can be heard
                t.any_sound |= heard.iter().flat_map(|h| &h.0).any(|&s| s != 0.0);
                t.audio.extend_from_slice(&both);
            });
        }
        if !open && capture.take().is_some() {
            theirs.live.finish();
            if let Some(mine) = &mut mine {
                mine.live.finish();
            }
        }
        if shared.cancel.load(Relaxed) {
            return Ok(());
        }
        // what is finished goes first; of what is still being said, the end read longest ago
        let now = clock.elapsed().as_secs_f64();
        let later = |e: &End| (e.live.idle(), e.read);
        let user_first = mine.as_ref().is_some_and(|m| later(m) < later(&theirs));
        let mut job = None;
        for user in [user_first, !user_first] {
            let Some(end) = (if user { mine.as_mut() } else { Some(&mut theirs) }) else { continue };
            if let Some(next) = end.live.next_job(now) {
                turn += 1;
                end.read = turn;
                job = Some((user, next));
                break;
            }
        }
        let Some((user, job)) = job else {
            if !open {
                return Ok(());
            }
            if theirs.live.idle() {
                guess(models, shared, &mut theirs)?;
                tell_pending(shared, &theirs, mine.as_ref());
            }
            continue;
        };
        let r = models.recogniser.transcribe(&job.audio, &models.options)?;
        let end = match &mut mine {
            Some(mine) if user => mine,
            _ => &mut theirs,
        };
        let committed = end.live.complete(&job, r.result, r.language, r.busy, clock.elapsed().as_secs_f64());
        end.pending = end.live.pending();
        let committed = match committed {
            Some(s) if user => Some(shared.edit(|t| said_by(s, t.speakers.user(&names.user)))),
            Some(s) if models.voice.is_none() && mine.is_some() => {
                Some(shared.edit(|t| said_by(s, t.speakers.the_rest(&names.others))))
            }
            Some(s) => Some(label(models, shared, s, &|a, b| theirs.sound(a, b))?),
            None => None,
        };
        shared.edit(|t| {
            t.busy += r.busy;
            t.stages.add(r.stages);
            t.done += if job.is_final() { seconds(job.audio.len()) } else { 0.0 };
            let Some(s) = committed else { return };
            let is_mine = |s: &Segment| {
                let who = s.words.first().and_then(|w| w.speaker);
                who.and_then(|w| t.speakers.get(w)).is_some_and(|s| s.mine)
            };
            if user {
                let others = t.segments.iter().rev().take(40).filter(|o| !is_mine(o)).chain(&theirs.pending);
                if call::is_echo(&s, others) {
                    return;
                }
            } else if mine.is_some() {
                // what got through before it was known to be theirs
                let around: Vec<Segment> = t.segments.iter().rev().take(40).filter(|o| !is_mine(o)).cloned().collect();
                let around: Vec<&Segment> = around.iter().chain([&s]).collect();
                let echoes: Vec<f64> = t
                    .segments
                    .iter()
                    .rev()
                    .take(40)
                    .filter(|m| is_mine(m) && call::is_echo(m, around.iter().copied()))
                    .map(|m| m.start)
                    .collect();
                let speakers = &t.speakers;
                t.segments.retain(|m| {
                    let who = m.words.first().and_then(|w| w.speaker).and_then(|w| speakers.get(w));
                    !(echoes.contains(&m.start) && who.is_some_and(|w| w.mine))
                });
            }
            call::insert(&mut t.segments, s);
        });
        if let Some(mine) = &mut mine
            && !mine.pending.is_empty()
        {
            let id = shared.edit(|t| t.speakers.user(&names.user));
            mine.pending = std::mem::take(&mut mine.pending).into_iter().map(|s| said_by(s, id)).collect();
        }
        tell_pending(shared, &theirs, mine.as_ref());
    }
}

fn said_by(mut segment: Segment, speaker: usize) -> Segment {
    for w in &mut segment.words {
        (w.speaker, w.guess) = (Some(speaker), false);
    }
    segment
}

/// Shows what both ends are still saying.
fn tell_pending(shared: &Shared, theirs: &End, mine: Option<&End>) {
    let mut pending = theirs.pending.clone();
    let user = mine.map_or(&[][..], |m| &m.pending);
    let changed = {
        let t = shared.read();
        t.speakers.annotate(&mut pending);
        for s in user {
            if !call::is_echo(s, t.segments.iter().rev().take(10).chain(&theirs.pending)) {
                call::insert(&mut pending, s.clone());
            }
        }
        pending != t.pending
    };
    if changed {
        shared.edit(|t| t.pending = pending);
    }
}

fn mix((others, user): &Heard) -> Vec<f32> {
    others.iter().enumerate().map(|(i, s)| (s + user.get(i).unwrap_or(&0.0)).clamp(-1.0, 1.0)).collect()
}

/// Transcribes a whole recording as fast as it goes, adding to what `shared` has of it already.
pub fn run_ahead(models: Models, shared: &Shared) {
    let result = run_ahead_inner(&models, shared);
    finish(shared, result);
}

fn run_ahead_inner(models: &Models, shared: &Shared) -> Result<()> {
    let audio = std::mem::take(&mut shared.read().audio);
    let chunks = chunker::split(&audio, models.recogniser.longest());
    shared.edit(|t| t.audio = audio);
    let total = chunks.len().max(1);
    let done = shared.read().chunks;
    let whole = |start: f64, end: f64| sound_of(shared, start, end);
    for (i, range) in chunks.into_iter().enumerate().skip(done) {
        if shared.stop.load(Relaxed) {
            return Ok(());
        }
        let piece = shared.read().audio[range.clone()].to_vec();
        let r = models.recogniser.transcribe(&piece, &models.options)?;
        let (start, end) = (seconds(range.start), seconds(range.end));
        let segment =
            r.result.into_segment(start, end, r.language).map(|s| label(models, shared, s, &whole)).transpose()?;
        shared.edit(|t| {
            t.busy += r.busy;
            t.stages.add(r.stages);
            t.done += end - start;
            t.chunks = i + 1;
            t.progress = Some(t.chunks as f32 / total as f32);
            t.segments.extend(segment);
        });
    }
    Ok(())
}

fn sound_of(shared: &Shared, start: f64, end: f64) -> Vec<f32> {
    let t = shared.read();
    let to = samples(end + 0.05).min(t.audio.len());
    t.audio[samples(start - 0.05).min(to)..to].to_vec()
}

/// Gives a segment's words their speakers. Prints are taken with the transcript unlocked: they're slow.
fn label(
    models: &Models,
    shared: &Shared,
    mut segment: Segment,
    sound: &dyn Fn(f64, f64) -> Vec<f32>,
) -> Result<Segment> {
    let Some(voice) = &models.voice else { return Ok(segment) };
    let phrases = phrases(&segment.words);
    let prints = phrases
        .iter()
        .map(|p| p.wants_print().then(|| voice.print(&sound(p.start, p.end))).transpose())
        .collect::<Result<Vec<_>>>()?;
    shared.edit(|t| t.speakers.label(&mut segment, &phrases, &prints, &t.voices));
    Ok(segment)
}

/// Guesses who is speaking one phrase of what's still being said.
fn guess(models: &Models, shared: &Shared, theirs: &mut End) -> Result<()> {
    let Some(voice) = &models.voice else { return Ok(()) };
    let wanted = {
        let t = shared.read();
        t.speakers.wants_guess(&theirs.pending, seconds(t.audio.len()))
    };
    let Some(phrase) = wanted else { return Ok(()) };
    let print = voice.print(&theirs.sound(phrase.start, phrase.end))?;
    shared.edit(|t| t.speakers.guess(&phrase, &print));
    Ok(())
}

/// Saves audio as a 16-bit WAV, to play it back.
pub fn write_wav(path: &std::path::Path, audio: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: transcriber_core::SAMPLE_RATE as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut out = hound::WavWriter::create(path, spec)?;
    for s in audio {
        out.write_sample((s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)?;
    }
    Ok(out.finalize()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recogniser::Heard as Read;
    use std::sync::mpsc::channel;
    use transcriber_core::SAMPLE_RATE;
    use transcriber_core::types::{Recognised, Word};

    fn rms(audio: &[f32]) -> f64 {
        (audio.iter().map(|&s| f64::from(s * s)).sum::<f64>() / audio.len().max(1) as f64).sqrt()
    }

    /// Stands in for the model: it tells who speaks by how loud they are, and writes their word and which time it is.
    struct Pretend {
        fails: bool,
        /// Told to give up as soon as it has read this many pieces.
        cancels: Mutex<Option<(usize, Arc<Shared>)>>,
    }

    impl Recognise for Pretend {
        fn longest(&self) -> usize {
            chunker::SHORT
        }

        fn transcribe(&self, audio: &[f32], _: &Options) -> Result<Read> {
            anyhow::ensure!(!self.fails, "the model broke");
            let loud: Vec<bool> = audio.chunks(160).map(|c| rms(c) > 0.01).collect();
            let from = loud.iter().position(|&l| l);
            let mut words = vec![];
            if let Some(from) = from {
                let to = loud.iter().rposition(|&l| l).unwrap() + 1;
                let peak = audio.iter().fold(0.0f32, |a, s| a.max(s.abs()));
                let said = if peak > 0.35 { "theirs" } else { "mine" };
                words.push(Word::new(said, from as f64 / 100.0, to as f64 / 100.0));
            }
            let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            if let Some((left, shared)) = &mut *self.cancels.lock().unwrap() {
                *left -= 1;
                if *left == 0 {
                    shared.stop();
                }
            }
            let result = Recognised { text, words, incomplete: false };
            Ok(Read { result, language: Some("es".into()), busy: 0.01, stages: Stages::default() })
        }
    }

    fn models(fails: bool) -> Models {
        Models {
            recogniser: Arc::new(Pretend { fails, cancels: Mutex::new(None) }),
            voice: None,
            options: Options::default(),
        }
    }

    const THEM: f32 = 0.5;
    const ME: f32 = 0.2;

    /// Sound where someone speaks, from and to some seconds.
    fn sound(seconds: f64, spoken: &[(f64, f64, f32)]) -> Vec<f32> {
        let loud = |t: f64| spoken.iter().find(|s| t >= s.0 && t < s.1).map_or(0.0, |s| s.2);
        (0..samples(seconds))
            .map(|i| loud(i as f64 / SAMPLE_RATE as f64) * (i as f32 * 220.0 * std::f32::consts::TAU / 16_000.0).sin())
            .collect()
    }

    /// Sends what each end says a tenth of a second at a time, and listens to it all.
    fn hear(theirs: &[f32], mine: &[f32], shared: &Shared) {
        let (to, audio) = channel();
        let mut mine = mine.chunks(SAMPLE_RATE / 10);
        for pcm in theirs.chunks(SAMPLE_RATE / 10) {
            to.send((pcm.to_vec(), mine.next().unwrap_or_default().to_vec())).unwrap();
        }
        drop(to);
        let names = Names { user: "Ana".into(), others: "Los demás".into() };
        listen(models(false), audio, Some(()), &names, shared);
    }

    /// Who said what, and when.
    fn said(shared: &Shared) -> Vec<(Option<String>, String, i64)> {
        let t = shared.read();
        let who = |s: &Segment| Some(t.speakers.get(s.words[0].speaker?)?.name.clone().unwrap_or_default());
        t.segments
            .iter()
            .map(|s| (who(s), s.text.to_lowercase().replace('.', ""), s.words[0].start.round() as i64))
            .collect()
    }

    #[test]
    fn a_call_tells_the_user_from_the_others_in_order() {
        let shared = Shared::default();
        let theirs = sound(16.0, &[(1.0, 3.0, THEM), (9.0, 11.0, THEM)]);
        let mine = sound(16.0, &[(5.0, 7.0, ME), (13.0, 14.5, ME)]);
        hear(&theirs, &mine, &shared);
        let one = |who: &str, what: &str, at| (Some(who.to_owned()), what.to_owned(), at);
        assert_eq!(
            said(&shared),
            [
                one("Los demás", "theirs", 1),
                one("Ana", "mine", 5),
                one("Los demás", "theirs", 9),
                one("Ana", "mine", 13)
            ]
        );
        let t = shared.read();
        assert!(t.finished && t.error.is_none() && t.pending.is_empty() && t.any_sound);
        // the recording has both
        let loud = |from: f64, to: f64| rms(&t.audio[samples(from)..samples(to)]);
        assert_eq!(t.audio.len(), theirs.len());
        assert!(loud(1.5, 2.5) > 0.3 && loud(5.5, 6.5) > 0.1 && loud(7.5, 8.5) == 0.0);
    }

    #[test]
    fn whoever_starts_first_goes_first_when_both_speak_at_once() {
        let shared = Shared::default();
        // the user is done long after the other, but started before
        hear(&sound(12.0, &[(3.0, 4.5, THEM)]), &sound(12.0, &[(2.0, 8.0, ME)]), &shared);
        let order: Vec<_> = said(&shared).into_iter().map(|s| (s.1, s.2)).collect();
        assert_eq!(order, [("mine".to_owned(), 2), ("theirs".to_owned(), 3)]);
    }

    #[test]
    fn a_call_that_starts_late_keeps_its_times() {
        let shared = Shared::default();
        let (to, audio) = channel();
        let theirs = sound(16.0, &[(1.0, 3.0, THEM)]);
        let mine = sound(16.0, &[(10.0, 12.0, ME)]);
        for (i, (a, b)) in theirs.chunks(1600).zip(mine.chunks(1600)).enumerate() {
            // until the eighth second the user isn't heard at all
            to.send((a.to_vec(), if i < 80 { vec![] } else { b.to_vec() })).unwrap();
        }
        drop(to);
        listen(models(false), audio, Some(()), &Names { user: "Yo".into(), others: "Los demás".into() }, &shared);
        let t = said(&shared);
        assert_eq!((t.len(), t[1].0.as_deref(), t[1].2), (2, Some("Yo"), 10), "{t:?}");
    }

    #[test]
    fn without_a_call_nobody_is_named() {
        let shared = Shared::default();
        hear(&sound(5.0, &[(1.0, 3.0, THEM)]), &[], &shared);
        assert_eq!(said(&shared), [(None, "theirs".to_owned(), 1)]);
        // and the user's voice alone doesn't say that the app can be heard
        let shared = Shared::default();
        hear(&sound(5.0, &[]), &sound(5.0, &[(1.0, 3.0, ME)]), &shared);
        assert!(!shared.read().any_sound);
    }

    #[test]
    fn stopping_keeps_what_was_heard_and_cancelling_gives_up() {
        for cancel in [false, true] {
            let shared = Arc::new(Shared::default());
            let (to, audio) = channel();
            to.send((sound(3.0, &[(1.0, 3.0, THEM)]), vec![])).unwrap();
            if cancel {
                shared.cancel()
            } else {
                shared.stop()
            }
            let alive = Arc::new(());
            let names = Names { user: "Yo".into(), others: "Los demás".into() };
            // the other side is still there: it ends because it was told to
            listen(models(false), audio, Some(alive.clone()), &names, &shared);
            assert!(to.send(Heard::default()).is_err());
            assert_eq!((said(&shared).len(), Arc::strong_count(&alive)), (usize::from(!cancel), 1));
            assert!(shared.read().finished);
        }
    }

    #[test]
    fn a_model_that_breaks_says_why() {
        let shared = Shared::default();
        let (to, audio) = channel();
        to.send((sound(4.0, &[(1.0, 2.0, THEM)]), vec![])).unwrap();
        drop(to);
        listen(models(true), audio, None::<()>, &Names { user: "Yo".into(), others: "Ellos".into() }, &shared);
        let t = shared.read();
        assert_eq!((t.finished, t.error.as_deref()), (true, Some("the model broke")));
    }

    #[test]
    fn a_recording_is_read_whole_and_carries_on_where_it_was() {
        let spoken: Vec<_> = (0..12).map(|i| (f64::from(i) * 10.0 + 1.0, f64::from(i) * 10.0 + 8.0, THEM)).collect();
        let audio = sound(120.0, &spoken);
        let whole = Shared::default();
        whole.edit(|t| t.audio = audio.clone());
        run_ahead(models(false), &whole);
        let state = |s: &Shared| {
            let t = s.read();
            (t.chunks, t.segments.len(), t.finished, t.progress)
        };
        let (chunks, _, finished, progress) = state(&whole);
        assert!(chunks > 3 && finished && progress.is_none());

        let shared = Arc::new(Shared::default());
        shared.edit(|t| t.audio = audio);
        let cancels = Mutex::new(Some((2, shared.clone())));
        let stopped = Models { recogniser: Arc::new(Pretend { fails: false, cancels }), ..models(false) };
        run_ahead(stopped, &shared);
        assert_eq!((state(&shared).0, state(&shared).1), (2, 2));
        let again = Shared::default();
        std::mem::swap(&mut *again.read(), &mut *shared.read());
        run_ahead(models(false), &again);
        assert_eq!(said(&again), said(&whole));
        assert_eq!(again.read().audio.len(), samples(120.0));
    }

    #[test]
    fn words_can_be_given_to_someone_else() {
        let shared = Shared::default();
        hear(&sound(12.0, &[(1.0, 3.0, THEM)]), &sound(12.0, &[(5.0, 7.0, ME)]), &shared);
        let before = shared.version();
        shared.give((4.5, 7.5), None, None).unwrap();
        assert!(shared.version() > before);
        let t = shared.read();
        let who: Vec<_> = t.segments.iter().map(|s| s.words[0].speaker.unwrap()).collect();
        assert!(who[1] != who[0] && !t.speakers.get(who[1]).unwrap().mine, "{who:?}");
    }

    #[test]
    fn a_recording_is_written_as_it_was_heard() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("a.wav");
        write_wav(&path, &[0.0, 0.5, -0.5, 2.0, -2.0]).unwrap();
        let mut back = hound::WavReader::open(&path).unwrap();
        assert_eq!((back.spec().sample_rate, back.spec().channels), (16_000, 1));
        let s: Vec<i16> = back.samples().map(Result::unwrap).collect();
        assert_eq!(s, [0, 16383, -16383, 32767, -32767]); // too loud is cut, not wrapped around
    }
}
