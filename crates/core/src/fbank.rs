//! Kaldi-style log mel filterbanks, as WeSpeaker was trained on. Ported from Earshot's `src/fbank.ts` (Apache 2.0).
//!
//! 25 ms frames every 10 ms, DC removal, 0.97 pre-emphasis, 512-point power spectrum, 80 mel bands from 20 Hz, on
//! int16-scale samples; then each band's mean over the utterance is subtracted.

use std::f64::consts::PI;
use std::sync::LazyLock;

const SAMPLE_RATE: f64 = 16_000.0;
const WINDOW: usize = 400;
const HOP: usize = 160;
const NFFT: usize = 512;
const LOW_HZ: f64 = 20.0;
pub const N_MEL: usize = 80;

struct Band {
    first: usize,
    weights: Vec<f64>,
}

struct Tables {
    hamming: Vec<f64>,
    bands: Vec<Band>,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let mel = |f: f64| 1127.0 * (1.0 + f / 700.0).ln();
    let lo = mel(LOW_HZ);
    let step = (mel(SAMPLE_RATE / 2.0) - lo) / (N_MEL + 1) as f64;
    let bands = (0..N_MEL)
        .map(|m| {
            let left = lo + m as f64 * step;
            let (center, right) = (left + step, left + 2.0 * step);
            let weight = |k: usize| {
                let x = mel(k as f64 * SAMPLE_RATE / NFFT as f64);
                ((x - left) / (center - left)).min((right - x) / (right - center))
            };
            let first = (0..NFFT / 2).find(|&k| weight(k) > 0.0).unwrap_or(0);
            let weights = (first..NFFT / 2).map(weight).take_while(|&w| w > 0.0).collect();
            Band { first, weights }
        })
        .collect();
    let angle = |i: usize| 2.0 * PI * i as f64 / NFFT as f64;
    Tables {
        hamming: (0..WINDOW).map(|i| 0.54 - 0.46 * (2.0 * PI * i as f64 / (WINDOW - 1) as f64).cos()).collect(),
        bands,
        cos: (0..NFFT / 2).map(|i| angle(i).cos()).collect(),
        sin: (0..NFFT / 2).map(|i| -angle(i).sin()).collect(),
    }
});

/// In-place radix-2 complex FFT of size `NFFT`.
fn fft(re: &mut [f64; NFFT], im: &mut [f64; NFFT], t: &Tables) {
    for i in 0..NFFT {
        let j = i.reverse_bits() >> (usize::BITS - NFFT.trailing_zeros());
        if j > i {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= NFFT {
        let (half, step) = (size / 2, NFFT / size);
        for start in (0..NFFT).step_by(size) {
            for k in 0..half {
                let (c, s) = (t.cos[k * step], t.sin[k * step]);
                let (a, b) = (start + k, start + k + half);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                re[a] += tr;
                im[a] += ti;
            }
        }
        size *= 2;
    }
}

/// Mean-normalised features for 16 kHz mono audio in -1..1, row-major `[frames, N_MEL]`.
pub fn fbank(audio: &[f32]) -> Vec<f32> {
    let t = &*TABLES;
    let mut out: Vec<f32> = Vec::with_capacity(audio.len() / HOP * N_MEL);
    for frame in audio.windows(WINDOW).step_by(HOP) {
        let mut x: Vec<f64> = frame.iter().map(|&s| f64::from(s) * 32768.0).collect();
        let mean = x.iter().sum::<f64>() / WINDOW as f64;
        x.iter_mut().for_each(|s| *s -= mean);
        for i in (1..WINDOW).rev() {
            x[i] -= 0.97 * x[i - 1];
        }
        x[0] -= 0.97 * x[0];
        let (mut re, mut im) = ([0.0; NFFT], [0.0; NFFT]);
        for i in 0..WINDOW {
            re[i] = x[i] * t.hamming[i];
        }
        fft(&mut re, &mut im, t);
        out.extend(t.bands.iter().map(|band| {
            let energy: f64 = (band.first..).zip(&band.weights).map(|(k, w)| w * (re[k] * re[k] + im[k] * im[k])).sum();
            energy.max(f64::from(f32::EPSILON)).ln() as f32
        }));
    }
    let frames = out.len() / N_MEL;
    for m in 0..N_MEL {
        let band = || (0..frames).map(|f| f * N_MEL + m);
        let mean = band().map(|i| f64::from(out[i])).sum::<f64>() / frames.max(1) as f64;
        for i in band() {
            out[i] = (f64::from(out[i]) - mean) as f32;
        }
    }
    out
}
