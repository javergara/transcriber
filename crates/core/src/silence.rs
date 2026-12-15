//! Shortening pauses during playback. They are found once from the recording's loudness, with a threshold set from its
//! own noise floor and speech level. Each long pause keeps its edges and a share of its length; the rest is played fast
//! or jumped over. Transcribed words are never sped up: they veto any part of a pause they overlap.
use crate::types::Word;

const MIN_GAP: f64 = 0.3;
/// Kept after speech stops, and before it starts again.
const AFTER: f64 = 0.1;
const BEFORE: f64 = 0.07;
const SHARE: f64 = 0.2;
const MOST: f64 = 0.4;
/// A sound shorter than this (a click) doesn't end a pause.
const ISLAND: f64 = 0.1;
const LEAST: f64 = 0.05;
/// How a pause is shortened: played this much faster, or jumped over if longer than `JUMP` seconds.
pub const FAST: f32 = 4.0;
const JUMP: f64 = 1.5;

pub type Span = (f64, f64);

/// The removable parts of the pauses, given the RMS of each `step` seconds.
pub fn find(levels: &[f32], step: f64) -> Vec<Span> {
    let n = levels.len();
    let db: Vec<f64> = (0..n)
        .map(|i| {
            let near = &levels[i.saturating_sub(1)..(i + 2).min(n)];
            20.0 * (near.iter().map(|&v| f64::from(v)).sum::<f64>() / near.len() as f64).max(1e-6).log10()
        })
        .collect();
    let mut audible: Vec<f64> = db.iter().copied().filter(|&v| v > -100.0).collect();
    if n < 3 || audible.is_empty() {
        return vec![];
    }
    audible.sort_by(f64::total_cmp);
    let at = |p: f64| audible[((audible.len() as f64 * p) as usize).min(audible.len() - 1)];
    let threshold = (at(0.1) + 8.0).min(at(0.95) - 12.0).clamp(-55.0, -32.0);

    let mut runs: Vec<(usize, usize)> = vec![];
    let mut i = 0;
    while i < n {
        if db[i] >= threshold {
            i += 1;
            continue;
        }
        let end = (i..n).find(|&j| db[j] >= threshold).unwrap_or(n);
        match runs.last_mut() {
            Some(last) if (i - last.1) as f64 * step < ISLAND => last.1 = end,
            _ => runs.push((i, end)),
        }
        i = end;
    }
    runs.into_iter()
        .filter(|&(a, b)| a > 0 && b < n) // what comes before and after all speech isn't a pause
        .filter_map(|(a, b)| {
            let (a, b) = (a as f64 * step, b as f64 * step);
            let gap = b - a;
            let keep = MOST.min(AFTER + BEFORE + SHARE * (gap - AFTER - BEFORE));
            let cut = (a + AFTER, b - (keep - AFTER));
            (gap >= MIN_GAP && cut.1 - cut.0 > LEAST).then_some(cut)
        })
        .collect()
}

/// The parts of the cuts that stay clear of words (both in order of time).
pub fn clear_of_words<'a>(cuts: &[Span], words: impl Iterator<Item = &'a Word>) -> Vec<Span> {
    let mut words = words.peekable();
    let mut out = vec![];
    for &(from, to) in cuts {
        let mut a = from;
        while let Some(w) = words.peek().filter(|w| w.start - BEFORE < to) {
            let (start, end) = (w.start - BEFORE, w.end + AFTER);
            if end > a {
                if start - a > LEAST {
                    out.push((a, start));
                }
                a = end;
            }
            if end > to {
                break; // it may reach the next cut too
            }
            words.next();
        }
        if to - a > LEAST {
            out.push((a, to));
        }
    }
    out
}

/// Listening time taken off at normal speed, in seconds.
pub fn saved(cuts: &[Span]) -> f64 {
    cuts.iter().map(|(a, b)| if b - a > JUMP { b - a } else { (b - a) * (1.0 - 1.0 / f64::from(FAST)) }).sum()
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// Play at the chosen speed; a cut starts in this many seconds of the recording, if one is left.
    Normal(Option<f64>),
    /// Play fast for this many seconds of the recording.
    Fast(f64),
    Jump(f64),
}

/// What to do when playback is at `t`.
pub fn step(cuts: &[Span], t: f64) -> Step {
    let next = cuts.partition_point(|c| c.1 <= t);
    match cuts.get(next) {
        None => Step::Normal(None),
        Some(&(a, _)) if t < a => Step::Normal(Some(a - t)),
        Some(&(_, b)) if b - t > JUMP => Step::Jump(b),
        Some(&(_, b)) => Step::Fast(b - t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEECH: f64 = 0.1;
    const ROOM: f64 = 0.002;

    fn levels(pieces: &[(f64, f64)]) -> Vec<f32> {
        let flat = pieces.iter().flat_map(|&(s, v)| std::iter::repeat_n(v, (s / 0.01).round() as usize));
        flat.enumerate().map(|(k, v)| (v * (1.0 + 0.1 * (k as f64).sin())) as f32).collect()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.03
    }

    #[test]
    fn long_pauses_keep_their_edges() {
        let cuts = find(&levels(&[(2.0, SPEECH), (2.0, ROOM), (2.0, SPEECH)]), 0.01);
        assert_eq!(cuts.len(), 1);
        assert!(near(cuts[0].0, 2.1) && near(2.0 - (cuts[0].1 - cuts[0].0), MOST), "{cuts:?}");
    }

    #[test]
    fn short_pauses_and_the_ends_are_left_alone() {
        assert!(find(&levels(&[(2.0, SPEECH), (0.25, ROOM), (2.0, SPEECH)]), 0.01).is_empty());
        assert!(find(&levels(&[(3.0, ROOM), (2.0, SPEECH), (3.0, ROOM)]), 0.01).is_empty());
    }

    #[test]
    fn a_click_does_not_split_a_pause_and_noisy_rooms_work() {
        let click = [(2.0, SPEECH), (1.0, ROOM), (0.04, SPEECH), (1.0, ROOM), (2.0, SPEECH)];
        assert_eq!(find(&levels(&click), 0.01).len(), 1);
        let noisy = [(2.0, SPEECH), (2.0, 0.01), (2.0, SPEECH), (2.0, 0.01), (2.0, SPEECH)];
        assert_eq!(find(&levels(&noisy), 0.01).len(), 2);
    }

    #[test]
    fn words_veto_what_they_overlap() {
        let words = [Word::new("a", 1.9, 2.1), Word::new("b", 2.9, 5.2)];
        let parts = clear_of_words(&[(1.0, 3.0), (5.0, 6.0)], words.iter());
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert!(near(parts[0].1, 1.83) && near(parts[1].0, 2.2) && near(parts[1].1, 2.83) && near(parts[2].0, 5.3));
    }

    #[test]
    fn short_cuts_play_fast_and_long_ones_are_jumped() {
        let cuts = [(1.0, 2.0), (5.0, 8.0)];
        assert_eq!(step(&cuts, 0.5), Step::Normal(Some(0.5)));
        assert_eq!(step(&cuts, 1.5), Step::Fast(0.5));
        assert_eq!(step(&cuts, 5.0), Step::Jump(8.0));
        assert_eq!(step(&cuts, 9.0), Step::Normal(None));
        assert!(near(saved(&cuts), 3.75));
    }
}
