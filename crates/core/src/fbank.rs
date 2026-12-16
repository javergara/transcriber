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

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, hz: f64) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| (0.3 * (2.0 * PI * hz * i as f64 / SAMPLE_RATE).sin()) as f32)
    }

    #[test]
    fn there_is_a_frame_each_hundredth_of_a_second() {
        assert_eq!(fbank(&vec![0.1; 16_000]).len(), 98 * N_MEL);
        assert_eq!(fbank(&vec![0.1; WINDOW]).len(), N_MEL);
        assert!(fbank(&vec![0.1; WINDOW - 1]).is_empty());
    }

    #[test]
    fn each_tone_is_in_its_band() {
        // half of one tone and half of another, as what doesn't change is taken out
        let audio: Vec<f32> = tone(16_000, 300.0).chain(tone(16_000, 3000.0)).collect();
        let f = fbank(&audio);
        let loudest = |frame: usize| {
            let row = &f[frame * N_MEL..][..N_MEL];
            (0..N_MEL).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap()
        };
        let mel = |hz: f64| 1127.0 * (1.0 + hz / 700.0).ln();
        let band = |hz: f64| ((mel(hz) - mel(LOW_HZ)) / (mel(8000.0) - mel(LOW_HZ)) * (N_MEL + 1) as f64) as i64 - 1;
        assert!((loudest(40) as i64 - band(300.0)).abs() <= 1, "{} {}", loudest(40), band(300.0));
        assert!((loudest(150) as i64 - band(3000.0)).abs() <= 1, "{} {}", loudest(150), band(3000.0));
    }

    #[test]
    fn the_transform_is_fouriers() {
        // noise, against the definition
        let mut seed = 7u32;
        let x: [f64; NFFT] = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / 8_388_608.0 - 1.0
        });
        let (mut re, mut im) = (x, [0.0; NFFT]);
        fft(&mut re, &mut im, &TABLES);
        for k in [0, 1, 5, 100, 255, 256, 400] {
            let angle = |i: usize| -2.0 * PI * ((i * k) % NFFT) as f64 / NFFT as f64;
            let real: f64 = x.iter().enumerate().map(|(i, s)| s * angle(i).cos()).sum();
            let imaginary: f64 = x.iter().enumerate().map(|(i, s)| s * angle(i).sin()).sum();
            assert!((re[k] - real).abs() < 1e-8 && (im[k] - imaginary).abs() < 1e-8, "{k}");
        }
    }

    #[test]
    fn a_microphone_thats_off_centre_makes_no_difference() {
        let audio: Vec<f32> = tone(8000, 300.0).chain(tone(8000, 2000.0)).collect();
        let off: Vec<f32> = audio.iter().enumerate().map(|(i, s)| s + if i < 8000 { 0.2 } else { -0.2 }).collect();
        let (a, b) = (fbank(&audio), fbank(&off));
        // away from where one tone gives way to the other
        let most = |from: usize, to: usize| {
            let frames = from * N_MEL..to * N_MEL;
            a[frames.clone()].iter().zip(&b[frames]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
        };
        assert!(most(0, 45) < 0.5 && most(52, 98) < 0.5, "{} {}", most(0, 45), most(52, 98));
    }

    #[test]
    fn how_loud_it_is_makes_no_difference() {
        let audio: Vec<f32> = tone(8000, 300.0).chain(tone(8000, 2000.0)).collect();
        let quiet: Vec<f32> = audio.iter().map(|s| s * 0.25).collect();
        let (a, b) = (fbank(&audio), fbank(&quiet));
        // around each tone's own band, which is well above the rounding
        let most = a.iter().zip(&b).filter(|(a, _)| **a > 3.0).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(most < 0.05, "{most}");
    }
}
