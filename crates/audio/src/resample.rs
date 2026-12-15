use std::f64::consts::PI;

const HALF_WIDTH: f64 = 16.0;
const STEPS: usize = 256;

/// Streaming windowed-sinc conversion of mono audio to 16 kHz.
pub struct Resampler {
    /// Input samples per output sample.
    ratio: f64,
    /// The low-pass kernel from its centre out, `STEPS` points per zero crossing.
    kernel: Vec<f32>,
    /// Input samples per zero crossing of the kernel.
    stretch: f64,
    buffer: Vec<f32>,
    /// Where the next output sample falls in `buffer`.
    at: f64,
}

impl Resampler {
    pub fn new(from: f64) -> Self {
        let ratio = from / super::SAMPLE_RATE as f64;
        let stretch = ratio.max(1.0) * 1.05; // cut off a little below the lower of the two Nyquist rates
        let kernel = (0..=(HALF_WIDTH * STEPS as f64) as usize)
            .map(|i| {
                let x = i as f64 / STEPS as f64;
                let sinc = if x == 0.0 { 1.0 } else { (PI * x).sin() / (PI * x) };
                (sinc * 0.5 * (1.0 + (PI * x / HALF_WIDTH).cos()) / stretch) as f32
            })
            .collect();
        let reach = (HALF_WIDTH * stretch).ceil();
        Self { ratio, kernel, stretch, buffer: vec![0.0; reach as usize], at: reach }
    }

    pub fn push(&mut self, input: &[f32]) -> Vec<f32> {
        if self.ratio == 1.0 {
            return input.to_vec();
        }
        self.buffer.extend_from_slice(input);
        let reach = HALF_WIDTH * self.stretch;
        let mut out = Vec::with_capacity((input.len() as f64 / self.ratio) as usize + 1);
        while self.at + reach < self.buffer.len() as f64 {
            let from = (self.at - reach).ceil().max(0.0) as usize;
            let to = (self.at + reach).floor() as usize;
            out.push(
                (from..=to)
                    .map(|i| {
                        let x = ((i as f64 - self.at).abs() / self.stretch * STEPS as f64).round() as usize;
                        self.buffer[i] * self.kernel[x.min(self.kernel.len() - 1)]
                    })
                    .sum(),
            );
            self.at += self.ratio;
        }
        let done = ((self.at - reach).floor().max(0.0) as usize).min(self.buffer.len());
        self.buffer.drain(..done);
        self.at -= done as f64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: f64) -> Vec<f32> {
        (0..rate as usize).map(|i| (2.0 * PI * hz * i as f64 / rate).sin() as f32).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn keeps_speech_and_drops_what_would_alias() {
        for rate in [48_000.0, 44_100.0] {
            let mut r = Resampler::new(rate);
            let out: Vec<f32> = tone(440.0, rate).chunks(512).flat_map(|c| r.push(c)).collect();
            assert!((15_950..=16_000).contains(&out.len()), "{}", out.len());
            assert!((rms(&out[1000..15_000]) - 0.707).abs() < 0.01);
            let high = Resampler::new(rate).push(&tone(10_000.0, rate));
            assert!(rms(&high[1000..15_000]) < 0.01, "{}", rms(&high[1000..15_000]));
        }
    }

    #[test]
    fn pieces_join_without_seams() {
        let input = tone(300.0, 48_000.0);
        let whole = Resampler::new(48_000.0).push(&input);
        let mut r = Resampler::new(48_000.0);
        let pieces: Vec<f32> = input.chunks(77).flat_map(|c| r.push(c)).collect();
        assert_eq!(whole.len(), pieces.len());
        assert!(whole.iter().zip(&pieces).all(|(a, b)| (a - b).abs() < 1e-4));
    }
}
