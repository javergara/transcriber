//! How loud a recording is over time, for drawing it.
use crate::{SAMPLE_RATE, rms};

pub const STEP: f64 = 0.01;
const FRAME: usize = SAMPLE_RATE / 100;

#[derive(Debug, Clone, Default)]
pub struct Loudness {
    frames: Vec<f32>,
    rest: Vec<f32>,
    reference: f32,
}

impl Loudness {
    pub fn of(audio: &[f32]) -> Self {
        let mut l = Self::default();
        l.push(audio);
        l.settle();
        l
    }

    pub fn push(&mut self, audio: &[f32]) {
        let mut data = std::mem::take(&mut self.rest);
        data.extend_from_slice(audio);
        let (frames, rest) = data.as_chunks::<FRAME>();
        for f in frames {
            self.frames.push(rms(f) as f32);
            if self.frames.len().is_multiple_of(100) || self.frames.len() == 10 {
                self.settle();
            }
        }
        self.rest = rest.to_vec();
    }

    /// Scales to the recording's own loud speech: the 95th percentile of what isn't silent.
    fn settle(&mut self) {
        // a few thousand frames say enough, however long the recording
        let step = (self.frames.len() / 4000).max(1);
        let mut v: Vec<f32> = self.frames.iter().step_by(step).copied().filter(|&x| x > 1e-4).collect();
        v.sort_by(f32::total_cmp);
        self.reference = v.get(v.len() * 95 / 100).copied().unwrap_or(0.05).max(1e-3);
    }

    /// RMS of each `STEP` seconds.
    pub fn frames(&self) -> &[f32] {
        &self.frames
    }

    pub fn duration(&self) -> f64 {
        self.frames.len() as f64 * STEP
    }

    /// The loudest moment between two times, 0..1.
    pub fn peak(&self, from: f64, to: f64) -> f32 {
        let a = ((from / STEP) as usize).min(self.frames.len());
        let b = ((to / STEP).ceil() as usize).clamp(a, self.frames.len());
        let loudest = self.frames[a..b].iter().copied().fold(0.0, f32::max);
        if self.reference == 0.0 { 0.0 } else { ((loudest / self.reference).sqrt() * 0.7).min(1.0) }
    }
}
