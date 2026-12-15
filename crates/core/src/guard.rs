//! Guards a decode against silence and repetition loops.
use crate::types::{Recognised, needs_space};
use crate::{SAMPLE_RATE, energy, seconds};

const SILENT_PEAK: f32 = 1e-3;
const WINDOW: usize = SAMPLE_RATE / 10;
const MIN_HALF: usize = 4 * SAMPLE_RATE;
const MAX_SPLITS: u32 = 2;

/// Whether text is stuck repeating itself: a phrase of 1 to 4 words, five times running.
pub fn has_loop(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    if words.len() < 10 {
        return false;
    }
    (1..=4).any(|span| {
        let (mut run, mut i) = (1, span);
        while i + span <= words.len() {
            if words[i..i + span] == words[i - span..i] {
                run += 1;
                if run >= 5 {
                    return true;
                }
                i += span;
            } else {
                run = 1;
                i += 1;
            }
        }
        false
    })
}

/// The quietest 0.1 s near the middle of the audio.
pub fn quiet_middle(audio: &[f32]) -> usize {
    let (n, mid) = (audio.len(), audio.len() / 2);
    let reach = (n / 4).min(2 * SAMPLE_RATE);
    (mid - reach..(mid + reach).saturating_sub(WINDOW))
        .step_by(WINDOW)
        .min_by(|&a, &b| energy(&audio[a..a + WINDOW]).total_cmp(&energy(&audio[b..b + WINDOW])))
        .map_or(mid, |i| i + WINDOW / 2)
}

/// Transcribes a piece of audio, skipping silence and redoing a looping or capped decode as two halves.
pub fn guarded<E>(audio: &[f32], transcribe: &mut dyn FnMut(&[f32]) -> Result<Recognised, E>) -> Result<Recognised, E> {
    guarded_at(audio, transcribe, 0)
}

fn guarded_at<E>(
    audio: &[f32],
    transcribe: &mut dyn FnMut(&[f32]) -> Result<Recognised, E>,
    depth: u32,
) -> Result<Recognised, E> {
    if audio.iter().all(|s| s.abs() < SILENT_PEAK) {
        return Ok(Recognised::default());
    }
    let whole = transcribe(audio)?;
    let good = !whole.incomplete && !has_loop(&whole.text);
    if good || depth >= MAX_SPLITS || audio.len() < 2 * MIN_HALF {
        return Ok(whole);
    }
    let cut = quiet_middle(audio);
    let mut out = guarded_at(&audio[..cut], transcribe, depth + 1)?;
    let second = guarded_at(&audio[cut..], transcribe, depth + 1)?;
    if !out.text.is_empty() && !second.text.is_empty() && needs_space(&out.text, &second.text) {
        out.text.push(' ');
    }
    out.text.push_str(&second.text);
    out.words.extend(second.words.into_iter().map(|mut w| {
        w.start += seconds(cut);
        w.end += seconds(cut);
        w
    }));
    out.incomplete |= second.incomplete;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Word;
    use std::convert::Infallible;

    fn tone(secs: usize) -> Vec<f32> {
        (0..secs * SAMPLE_RATE).map(|i| 0.3 * (i as f32 / 7.0).sin()).collect()
    }

    #[test]
    fn loops_are_told_from_ordinary_repetition() {
        assert!(has_loop("Thank you. Thank you. Thank you. Thank you. Thank you. Thank you."));
        assert!(!has_loop("No, no, no, I said the other one. The red one, not the blue one, the red one."));
        assert!(!has_loop("you know it was, you know, fine, you know, and then you know we left"));
        assert!(!has_loop("short"));
    }

    #[test]
    fn cuts_in_the_quietest_spot_near_the_middle() {
        let mut a = tone(10);
        a[88_000..91_200].fill(0.0);
        assert!((88_000..=91_200).contains(&quiet_middle(&a)));
    }

    #[test]
    fn silence_is_not_decoded() {
        let r = guarded::<Infallible>(&vec![0.0; 20 * SAMPLE_RATE], &mut |_| panic!("decoded silence"));
        assert_eq!(r.unwrap(), Recognised::default());
    }

    #[test]
    fn a_looping_decode_is_redone_in_halves() {
        let mut audio = tone(20);
        audio[10 * SAMPLE_RATE..10 * SAMPLE_RATE + 3200].fill(0.0);
        let mut calls = 0;
        let r = guarded::<Infallible>(&audio, &mut |_| {
            calls += 1;
            Ok(Recognised {
                text: ["la la la la la la la la la la la", "first half", "second half"][calls - 1].into(),
                words: vec![Word::new("w", 1.0, 2.0)],
                incomplete: false,
            })
        })
        .unwrap();
        assert_eq!((calls, r.text.as_str()), (3, "first half second half"));
        assert!(r.words[1].start > 10.0 && r.words[1].start < 11.5);
    }
}
