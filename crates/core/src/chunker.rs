//! Splits long recordings into pieces the model can decode in one go, cutting at quiet points.
use crate::{SAMPLE_RATE, energy};
use std::ops::Range;

/// The longest piece, in seconds, for models that time words; and for those that don't, whose words are spread over it.
pub const LONG: usize = 35;
pub const SHORT: usize = 12;
const WINDOW: usize = SAMPLE_RATE / 10;

/// Sample ranges of at most `longest` seconds, each cut at the quietest 0.1 s of its last seventh or third.
pub fn split(audio: &[f32], longest: usize) -> Vec<Range<usize>> {
    let longest = longest * SAMPLE_RATE;
    let search = (longest / 3).min(5 * SAMPLE_RATE);
    let mut out = vec![];
    let mut start = 0;
    while start + longest < audio.len() {
        let from = start + longest - search;
        let cut = (from..start + longest - WINDOW)
            .step_by(WINDOW)
            .min_by(|&a, &b| energy(&audio[a..a + WINDOW]).total_cmp(&energy(&audio[b..b + WINDOW])))
            .unwrap_or(from);
        out.push(start..cut);
        start = cut;
    }
    if start < audio.len() {
        out.push(start..audio.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_everything_and_cuts_in_the_quiet() {
        let mut audio = vec![0.3; 80 * SAMPLE_RATE];
        audio[32 * SAMPLE_RATE..33 * SAMPLE_RATE].fill(0.0);
        let chunks = split(&audio, LONG);
        assert_eq!(chunks[0], 0..32 * SAMPLE_RATE);
        assert!(chunks.windows(2).all(|w| w[0].end == w[1].start));
        assert!(chunks.iter().all(|c| !c.is_empty() && c.len() <= LONG * SAMPLE_RATE));
        assert_eq!(chunks.last().unwrap().end, audio.len());
    }

    #[test]
    fn short_audio_stays_whole() {
        assert!(split(&[0.1; 100], LONG).iter().eq([&(0..100)]));
        assert!(split(&[], LONG).is_empty());
    }

    #[test]
    fn pieces_can_be_shorter() {
        let audio = vec![0.3; 60 * SAMPLE_RATE];
        let chunks = split(&audio, SHORT);
        assert!(chunks.len() >= 5 && chunks.iter().all(|c| c.len() <= SHORT * SAMPLE_RATE));
    }
}
