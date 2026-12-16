//! Transcription logic with no UI and no platform APIs. Audio is 16 kHz mono `f32` in -1..1; times are seconds.
//!
//! Much of this is a Rust port of Earshot (github.com/rjwittams/earshot, Apache 2.0); see NOTICE.

pub mod call;
pub mod chunker;
pub mod export;
pub mod fbank;
pub mod guard;
pub mod language;
pub mod layout;
pub mod live;
pub mod loudness;
pub mod silence;
pub mod speakers;
pub mod title;
pub mod types;

pub const SAMPLE_RATE: usize = 16_000;

/// A time in seconds as a sample index.
pub fn samples(seconds: f64) -> usize {
    (seconds.max(0.0) * SAMPLE_RATE as f64) as usize
}

/// A sample index as a time in seconds.
pub fn seconds(samples: usize) -> f64 {
    samples as f64 / SAMPLE_RATE as f64
}

pub(crate) fn energy(audio: &[f32]) -> f64 {
    audio.iter().map(|&s| f64::from(s) * f64::from(s)).sum()
}

pub(crate) fn rms(audio: &[f32]) -> f64 {
    (energy(audio) / audio.len().max(1) as f64).sqrt()
}
