//! Where audio comes from and goes to on macOS. Everything handed out is 16 kHz mono `f32`.
pub mod apps;
pub mod call;
pub mod media;
pub mod mic;
pub mod player;
mod resample;
pub mod tab;

pub use resample::Resampler;

pub const SAMPLE_RATE: usize = 16_000;

/// Receives captured audio, on whichever thread captures it.
pub type Sink = Box<dyn FnMut(Vec<f32>) + Send>;
