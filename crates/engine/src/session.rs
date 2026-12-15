//! A transcription in progress: audio in, a transcript that the UI reads as it grows.
use crate::files;
use crate::recogniser::{Options, Recogniser, Stages, VoicePrinter};
use anyhow::Result;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use transcriber_core::live::Live;
use transcriber_core::loudness::Loudness;
use transcriber_core::speakers::{Speakers, Voices, phrases};
use transcriber_core::types::Segment;
use transcriber_core::{chunker, samples, seconds};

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
            let print = print_of(voice, self, w.start, w.end)?;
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
    pub recogniser: Arc<Recogniser>,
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

/// Transcribes audio as it arrives, until the sender goes or it's told to stop. `capture` is kept alive meanwhile.
pub fn listen<C: 'static>(models: Models, audio: Receiver<Vec<f32>>, capture: Option<C>, shared: &Shared) {
    let result = listen_inner(&models, &audio, capture, shared);
    finish(shared, result);
}

fn listen_inner<C>(models: &Models, audio: &Receiver<Vec<f32>>, capture: Option<C>, shared: &Shared) -> Result<()> {
    let clock = Instant::now();
    let mut live = Live::default();
    let mut capture = Some(capture);
    let mut open = true;
    loop {
        let mut heard: Vec<f32> = vec![];
        if open {
            match audio.recv_timeout(Duration::from_millis(50)) {
                Ok(pcm) => heard = pcm,
                Err(RecvTimeoutError::Disconnected) => open = false,
                Err(RecvTimeoutError::Timeout) => {}
            }
            heard.extend(audio.try_iter().flatten());
            if shared.stop.load(Relaxed) {
                open = false;
            }
        }
        if !heard.is_empty() {
            live.ingest(&heard);
            shared.edit(|t| {
                t.loudness.push(&heard);
                t.any_sound |= heard.iter().any(|&s| s != 0.0);
                t.audio.extend_from_slice(&heard);
            });
        }
        if !open && capture.take().is_some() {
            live.finish();
        }
        if shared.cancel.load(Relaxed) {
            return Ok(());
        }
        let Some(job) = live.next_job(clock.elapsed().as_secs_f64()) else {
            if !open {
                return Ok(());
            }
            if live.idle() {
                guess(models, shared)?;
            }
            continue;
        };
        let r = models.recogniser.transcribe(&job.audio, &models.options)?;
        let committed = live.complete(&job, r.result, r.language, r.busy, clock.elapsed().as_secs_f64());
        let committed = committed.map(|s| label(models, shared, s)).transpose()?;
        let mut pending = live.pending();
        shared.edit(|t| {
            t.busy += r.busy;
            t.stages.add(r.stages);
            t.done += if job.is_final() { seconds(job.audio.len()) } else { 0.0 };
            t.segments.extend(committed);
            t.speakers.annotate(&mut pending);
            t.pending = pending;
        });
    }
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
    for (i, range) in chunks.into_iter().enumerate().skip(done) {
        if shared.stop.load(Relaxed) {
            return Ok(());
        }
        let piece = shared.read().audio[range.clone()].to_vec();
        let r = models.recogniser.transcribe(&piece, &models.options)?;
        let (start, end) = (seconds(range.start), seconds(range.end));
        let segment = r.result.into_segment(start, end, r.language).map(|s| label(models, shared, s)).transpose()?;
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

fn print_of(voice: &VoicePrinter, shared: &Shared, start: f64, end: f64) -> Result<Vec<f32>> {
    let audio = {
        let t = shared.read();
        let to = samples(end + 0.05).min(t.audio.len());
        t.audio[samples(start - 0.05).min(to)..to].to_vec()
    };
    voice.print(&audio)
}

/// Gives a segment's words their speakers. Prints are taken with the transcript unlocked: they're slow.
fn label(models: &Models, shared: &Shared, mut segment: Segment) -> Result<Segment> {
    let Some(voice) = &models.voice else { return Ok(segment) };
    let phrases = phrases(&segment.words);
    let prints = phrases
        .iter()
        .map(|p| p.wants_print().then(|| print_of(voice, shared, p.start, p.end)).transpose())
        .collect::<Result<Vec<_>>>()?;
    shared.edit(|t| t.speakers.label(&mut segment, &phrases, &prints, &t.voices));
    Ok(segment)
}

/// Guesses who is speaking one phrase of what's still being said.
fn guess(models: &Models, shared: &Shared) -> Result<()> {
    let Some(voice) = &models.voice else { return Ok(()) };
    let wanted = {
        let t = shared.read();
        t.speakers.wants_guess(&t.pending, seconds(t.audio.len()))
    };
    let Some(phrase) = wanted else { return Ok(()) };
    let print = print_of(voice, shared, phrase.start, phrase.end)?;
    shared.edit(|t| {
        t.speakers.guess(&phrase, &print);
        t.speakers.annotate(&mut t.pending);
    });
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
