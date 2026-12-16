//! Live transcription: which audio to transcribe, when, and what it changes. No threads or clocks of its own.
//!
//! An energy VAD splits speech into utterances. The open utterance is read again every 0.3 s of new audio
//! (tentative text) and committed after 1 s of silence, or split at a quiet point after 20 s. After each re-read the
//! next waits until re-reads have had at most `PARTIAL_DUTY` of the time, so a slow device updates less often instead
//! of falling behind. Finished utterances always go first.
use crate::types::{Recognised, Segment, ends_sentence};
use crate::{SAMPLE_RATE, rms, seconds};
use std::collections::VecDeque;

const FRAME: usize = 480;
const PREROLL_FRAMES: usize = 17;
const END_SILENCE_FRAMES: usize = 33;
const MIN_SPEECH_FRAMES: usize = 9;
const PARTIAL_EVERY: usize = SAMPLE_RATE * 3 / 10;
const PARTIAL_DUTY: f64 = 0.6;
const MAX_UTTERANCE: usize = 20 * SAMPLE_RATE;
const SPLIT_FROM: usize = 5 * SAMPLE_RATE;
const SPLIT_TO: usize = 2 * SAMPLE_RATE;
const NOISE_HISTORY: usize = 100;
/// Lower than Earshot's 0.002: browsers raise a quiet microphone, and a quiet app stays quiet here.
const MIN_SPEECH_RMS: f64 = 0.0003;

struct Utterance {
    id: u64,
    audio: Vec<f32>,
    start: usize,
    speech: usize,
    silence: usize,
    read: usize,
    partial: Option<Segment>,
}

struct Finished {
    audio: Vec<f32>,
    start: usize,
    partial: Option<Segment>,
    forced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Commit { forced: bool },
    Partial { id: u64 },
}

/// Audio to transcribe now.
#[derive(Debug)]
pub struct Job {
    pub audio: Vec<f32>,
    start: usize,
    kind: Kind,
}

impl Job {
    pub fn is_final(&self) -> bool {
        matches!(self.kind, Kind::Commit { .. })
    }
}

#[derive(Default)]
pub struct Live {
    total: usize,
    carry: Vec<f32>,
    preroll: VecDeque<f32>,
    noise: VecDeque<f64>,
    open: Option<Utterance>,
    queue: VecDeque<Finished>,
    /// The next utterance continues a sentence that a forced split cut.
    continuing: bool,
    next_id: u64,
    next_partial_at: f64,
}

impl Live {
    /// Starts later than the recording: time counts from its beginning all the same.
    pub fn skip(&mut self, samples: usize) {
        self.total += samples;
    }

    /// Takes in new audio.
    pub fn ingest(&mut self, pcm: &[f32]) {
        let mut data = std::mem::take(&mut self.carry);
        data.extend_from_slice(pcm);
        let (frames, rest) = data.as_chunks::<FRAME>();
        for f in frames {
            self.frame(f);
            if self.open.as_ref().is_some_and(|u| u.audio.len() >= MAX_UTTERANCE) {
                self.force_split();
            }
        }
        self.carry = rest.to_vec();
    }

    fn frame(&mut self, f: &[f32]) {
        let level = rms(f);
        self.noise.push_back(level);
        if self.noise.len() > NOISE_HISTORY {
            self.noise.pop_front();
        }
        let mut sorted: Vec<f64> = self.noise.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let speech = level > MIN_SPEECH_RMS.max(3.0 * sorted[sorted.len() / 10]);
        self.total += FRAME;

        if let Some(u) = &mut self.open {
            u.audio.extend_from_slice(f);
            if speech {
                u.speech += 1;
                u.silence = 0;
            } else {
                u.silence += 1;
                if u.silence >= END_SILENCE_FRAMES {
                    self.end_utterance();
                }
            }
            return;
        }
        self.preroll.extend(f);
        if speech {
            let audio: Vec<f32> = self.preroll.drain(..).collect();
            let start = self.total - audio.len();
            self.next_id += 1;
            self.open =
                Some(Utterance { id: self.next_id, audio, start, speech: 1, silence: 0, read: 0, partial: None });
        } else if self.preroll.len() > PREROLL_FRAMES * FRAME {
            self.preroll.drain(..FRAME);
        }
    }

    fn end_utterance(&mut self) {
        if let Some(u) = self.open.take().filter(|u| u.speech >= MIN_SPEECH_FRAMES) {
            self.queue.push_back(Finished { audio: u.audio, start: u.start, partial: u.partial, forced: false });
        }
    }

    fn force_split(&mut self) {
        let Some(mut u) = self.open.take() else { return };
        let n = u.audio.len();
        let window = SAMPLE_RATE / 10;
        let cut = (n - SPLIT_FROM..=n - SPLIT_TO - window)
            .step_by(160)
            .min_by(|&a, &b| rms(&u.audio[a..a + window]).total_cmp(&rms(&u.audio[b..b + window])))
            .map_or(n - SPLIT_TO, |i| i + window / 2);
        let cut = cut / FRAME * FRAME;
        let rest = u.audio.split_off(cut);
        self.queue.push_back(Finished { audio: u.audio, start: u.start, partial: u.partial, forced: true });
        self.next_id += 1;
        self.open = Some(Utterance {
            id: self.next_id,
            speech: rest.len() / FRAME,
            audio: rest,
            start: u.start + cut,
            silence: 0,
            read: 0,
            partial: None,
        });
    }

    /// The audio is over: whatever is open is finished.
    pub fn finish(&mut self) {
        self.end_utterance();
    }

    /// What to transcribe at time `now` (any steady clock, in seconds), if anything.
    pub fn next_job(&mut self, now: f64) -> Option<Job> {
        if let Some(q) = self.queue.front() {
            return Some(Job { audio: q.audio.clone(), start: q.start, kind: Kind::Commit { forced: q.forced } });
        }
        let u = self.open.as_mut()?;
        if u.speech < MIN_SPEECH_FRAMES || u.audio.len() - u.read < PARTIAL_EVERY || now < self.next_partial_at {
            return None;
        }
        u.read = u.audio.len();
        Some(Job { audio: u.audio.clone(), start: u.start, kind: Kind::Partial { id: u.id } })
    }

    /// Takes a job's result, which took `busy` seconds and arrived at `now`. Returns the segment it committed.
    pub fn complete(
        &mut self,
        job: &Job,
        result: Recognised,
        language: Option<String>,
        busy: f64,
        now: f64,
    ) -> Option<Segment> {
        let end = seconds(job.start + job.audio.len());
        let mut segment = result.into_segment(seconds(job.start), end, language);
        if let Some(s) = segment.as_mut().filter(|_| self.continuing) {
            s.text = decapitalise(&s.text);
            if let Some(w) = s.words.first_mut() {
                w.text = decapitalise(&w.text);
            }
        }
        match job.kind {
            Kind::Commit { forced } => {
                self.queue.pop_front();
                if let Some(s) = &segment {
                    self.continuing = forced && !ends_sentence(&s.text);
                }
                segment
            }
            Kind::Partial { id } => {
                self.next_partial_at = now + busy * (1.0 - PARTIAL_DUTY) / PARTIAL_DUTY;
                if let Some(u) = self.open.as_mut().filter(|u| u.id == id) {
                    u.partial = segment;
                }
                None
            }
        }
    }

    /// What has been heard but not committed.
    pub fn pending(&self) -> Vec<Segment> {
        let queued = self.queue.iter().filter_map(|q| q.partial.clone());
        queued.chain(self.open.as_ref().and_then(|u| u.partial.clone())).collect()
    }

    pub fn idle(&self) -> bool {
        self.queue.is_empty()
    }
}

/// "The" becomes "the"; "NASA" and "I" stay.
fn decapitalise(text: &str) -> String {
    let Some((i, first)) = text.char_indices().find(|(_, c)| c.is_alphabetic()) else { return text.into() };
    let rest = &text[i + first.len_utf8()..];
    if !first.is_uppercase() || !rest.chars().next().is_some_and(char::is_lowercase) {
        return text.into();
    }
    format!("{}{}{rest}", &text[..i], first.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four syllables a second: a steady tone would count as background noise.
    fn speech(secs: f64) -> Vec<f32> {
        let loud = |i: usize| if i % 4000 < 3000 { 0.2 } else { 0.0001 };
        (0..crate::samples(secs)).map(|i| loud(i) * (i as f32 / 5.0).sin()).collect()
    }

    fn quiet(secs: f64) -> Vec<f32> {
        vec![0.0001; crate::samples(secs)]
    }

    /// Feeds audio in 43 ms pieces, transcribing at once; returns commits and the number of partial reads.
    fn run(live: &mut Live, audio: &[f32], text: &str, busy: f64) -> (Vec<Segment>, usize) {
        let (mut finals, mut partials, mut now) = (vec![], 0, 0.0);
        for piece in audio.chunks(683) {
            live.ingest(piece);
            now += seconds(piece.len());
            while let Some(job) = live.next_job(now) {
                partials += usize::from(!job.is_final());
                let r = Recognised { text: text.into(), ..Default::default() };
                finals.extend(live.complete(&job, r, None, busy, now));
            }
        }
        (finals, partials)
    }

    #[test]
    fn commits_after_a_second_of_silence() {
        let audio = [quiet(1.0), speech(2.0), quiet(1.5), speech(1.0), quiet(1.5)].concat();
        let mut live = Live::default();
        let (finals, partials) = run(&mut live, &audio, "Hola.", 0.0);
        assert_eq!(finals.len(), 2);
        assert!((finals[0].start - 0.5).abs() < 0.1, "{}", finals[0].start); // half a second before the speech
        assert!((finals[0].end - 4.0).abs() < 0.1, "{}", finals[0].end);
        assert!(partials > 5);
        assert!(live.pending().is_empty() && live.idle());
    }

    #[test]
    fn quiet_speech_is_heard() {
        let audio: Vec<f32> = [quiet(1.0), speech(2.0), quiet(1.5)].concat().iter().map(|s| s * 0.01).collect();
        assert_eq!(run(&mut Live::default(), &audio, "Hola.", 0.0).0.len(), 1);
    }

    #[test]
    fn a_click_is_not_an_utterance() {
        let audio = [quiet(1.0), speech(0.1), quiet(2.0)].concat();
        assert!(run(&mut Live::default(), &audio, "x", 0.0).0.is_empty());
    }

    #[test]
    fn long_speech_is_split_and_the_sentence_carries_on() {
        let mut audio = [quiet(1.0), speech(30.0), quiet(1.5)].concat();
        audio[crate::samples(17.0)..crate::samples(17.4)].fill(0.0001);
        let (finals, _) = run(&mut Live::default(), &audio, "The end", 0.0);
        assert_eq!(finals.len(), 2);
        assert!((finals[0].end - 17.2).abs() < 0.3, "{}", finals[0].end);
        assert_eq!(finals[1].text, "the end");
        assert_eq!(finals[0].end, finals[1].start);
    }

    #[test]
    fn a_slow_model_reads_less_often() {
        let audio = [quiet(1.0), speech(10.0), quiet(1.5)].concat();
        let fast = run(&mut Live::default(), &audio, "Hola.", 0.0).1;
        let slow = run(&mut Live::default(), &audio, "Hola.", 1.5).1;
        assert!(slow * 2 < fast, "{slow} vs {fast}");
    }

    #[test]
    fn stopping_flushes_what_is_open() {
        let mut live = Live::default();
        let (finals, _) = run(&mut live, &[quiet(1.0), speech(2.0)].concat(), "Hola.", 0.0);
        assert!(finals.is_empty());
        assert_eq!(live.pending().len(), 1);
        live.finish();
        assert!(live.next_job(9.0).unwrap().is_final());
    }

    #[test]
    fn decapitalises_words_not_acronyms() {
        assert_eq!(decapitalise("¿Qué tal"), "¿qué tal");
        assert_eq!(decapitalise("NASA says"), "NASA says");
        assert_eq!(decapitalise("I think"), "I think");
    }
}
