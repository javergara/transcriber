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

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f64, loud: f32) -> Vec<f32> {
        let n = (seconds * SAMPLE_RATE as f64) as usize;
        (0..n).map(|i| loud * (i as f32 * 440.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin()).collect()
    }

    #[test]
    fn silence_is_drawn_flat() {
        let l = Loudness::of(&[0.0; SAMPLE_RATE]);
        assert_eq!((l.frames().len(), l.duration(), l.peak(0.0, 1.0)), (100, 1.0, 0.0));
        assert_eq!(Loudness::default().peak(0.0, 1.0), 0.0);
    }

    #[test]
    fn a_quiet_recording_is_drawn_as_tall_as_a_loud_one() {
        for loud in [0.8, 0.02] {
            let l = Loudness::of(&[tone(1.0, loud), vec![0.0; SAMPLE_RATE]].concat());
            assert!((l.peak(0.2, 0.8) - 0.7).abs() < 0.02, "{loud}: {}", l.peak(0.2, 0.8));
            assert_eq!(l.peak(1.2, 1.8), 0.0);
        }
    }

    #[test]
    fn it_is_measured_against_the_loud_parts() {
        let l = Loudness::of(&[tone(1.0, 0.05), tone(1.0, 0.5)].concat());
        assert!((l.peak(1.2, 1.8) - 0.7).abs() < 0.02, "{}", l.peak(1.2, 1.8));
        assert!(l.peak(0.2, 0.8) < 0.3, "{}", l.peak(0.2, 0.8));
    }

    #[test]
    fn it_grows_as_the_sound_comes() {
        let audio = [tone(1.5, 0.3), tone(1.0, 0.6)].concat();
        let mut l = Loudness::default();
        audio.chunks(777).for_each(|c| l.push(c));
        assert_eq!(l.frames(), Loudness::of(&audio).frames());
    }

    #[test]
    fn times_outside_of_it_are_silent() {
        let l = Loudness::of(&tone(1.0, 0.5));
        assert_eq!((l.peak(5.0, 6.0), l.peak(0.8, 0.2)), (0.0, l.peak(0.8, 0.8)));
    }
}
