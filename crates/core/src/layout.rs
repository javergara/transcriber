//! Places the words of a transcript in lines. No drawing: widths come from the caller, in pixels.
//!
//! - Script: words flow like text, a paragraph per turn. With the waveform, each word's audio is stretched under it, the
//!   word widened if that would squeeze the audio too much, and long pauses folded.
//! - Timeline: a fixed scale, each line lasting the same; words at their times, on further lanes where they collide.
//!   Lines without words fold into one.
//! - Timeline on one lane: words at their times where there's room; where they crowd, time stretches.
use crate::export::paragraphs;
use crate::types::{Segment, Word, ends_sentence, is_cjk, join_words, needs_space};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pace {
    Script,
    Timeline { one_lane: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub pace: Pace,
    pub waveform: bool,
    pub width: f32,
    /// Size of the type, which other measures follow.
    pub size: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub speaker: Option<usize>,
    pub guess: bool,
    pub tentative: bool,
    pub x: f32,
    pub lane: u8,
    /// The type is drawn this much smaller, to fit.
    pub scale: f32,
}

/// A stretch of a line: pixels `x` show the times `t`. `rest`: a folded pause.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub x: (f32, f32),
    pub t: (f64, f64),
    pub rest: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// A speaker starts (or goes on, for a paragraph without its own heading).
    Heading {
        speaker: usize,
        start: f64,
    },
    Words {
        words: Vec<Placed>,
        pieces: Vec<Piece>,
        lanes: u8,
        paragraph_end: bool,
    },
    /// A line of a paragraph's translation.
    Translation {
        text: String,
        start: f64,
        paragraph_end: bool,
    },
    /// Time without words.
    Gap {
        from: f64,
        to: f64,
    },
}

impl Line {
    pub fn span(&self) -> (f64, f64) {
        match self {
            Line::Heading { start, .. } | Line::Translation { start, .. } => (*start, *start),
            Line::Gap { from, to } => (*from, *to),
            Line::Words { pieces, .. } => (pieces.first().map_or(0.0, |p| p.t.0), pieces.last().map_or(0.0, |p| p.t.1)),
        }
    }

    /// The time shown at `x`.
    pub fn time_at(&self, x: f32) -> Option<f64> {
        let Line::Words { pieces, .. } = self else { return None };
        let p = pieces.iter().find(|p| x < p.x.1).or(pieces.last())?;
        let f = f64::from(((x - p.x.0) / (p.x.1 - p.x.0).max(0.1)).clamp(0.0, 1.0));
        Some(p.t.0 + (p.t.1 - p.t.0) * f)
    }

    /// Where time `t` is, if it's on this line.
    pub fn x_at(&self, t: f64) -> Option<f32> {
        let Line::Words { pieces, .. } = self else { return None };
        let p = pieces.iter().find(|p| (p.t.0..p.t.1).contains(&t))?;
        Some(p.x.0 + (p.x.1 - p.x.0) * ((t - p.t.0) / (p.t.1 - p.t.0)) as f32)
    }
}

/// In pixels per second, at 16 px type.
const SCRIPT_SCALE: f32 = 90.0;
const TIMELINE_SCALE: f32 = 110.0;
const REST_WIDTH: f32 = 18.0;
const SCRIPT_REST: f64 = 0.6;
const TIMELINE_REST: f64 = 2.0;
const MIN_SCALE: f32 = 0.75;
const MAX_LANES: usize = 3;
const LANE_SPACE: f32 = 6.0;

struct Source<'a> {
    word: &'a Word,
    speaker: Option<usize>,
    tentative: bool,
    /// When the next word starts, or this one ends if it's the last.
    until: f64,
    space: bool,
}

/// A paragraph's sentences, as they are translated.
pub fn sentences(words: &[&Word]) -> Vec<String> {
    words.split_inclusive(|w| ends_sentence(&w.text)).map(|s| join_words(s.iter().copied())).collect()
}

/// Breaks a translation in lines, under the words just laid out.
fn wrap(text: &str, start: f64, width: f32, measure: &mut dyn FnMut(&str) -> f32, out: &mut Vec<Line>) {
    if let Some(Line::Words { paragraph_end, .. }) = out.last_mut() {
        *paragraph_end = false;
    }
    let space = measure(" ");
    let (mut line, mut used) = (String::new(), 0.0);
    // what has no spaces (Chinese, Japanese) can break anywhere
    let pieces = text.split(' ').flat_map(|word| {
        let whole = !word.chars().any(is_cjk);
        let parts = if whole { vec![word.to_owned()] } else { word.chars().map(String::from).collect() };
        let last = parts.len() - 1;
        parts.into_iter().enumerate().map(move |(i, p)| (p, i == last)).collect::<Vec<_>>()
    });
    for (piece, spaced) in pieces {
        let w = measure(&piece);
        if used + w > width && !line.is_empty() {
            out.push(Line::Translation { text: std::mem::take(&mut line), start, paragraph_end: false });
            used = 0.0;
        }
        line.push_str(&piece);
        used += w;
        if spaced {
            line.push(' ');
            used += space;
        }
    }
    out.push(Line::Translation { text: line, start, paragraph_end: true });
}

/// Lays out what's committed and what's pending.
pub fn layout<'a>(
    segments: &'a [Segment],
    pending: &'a [Segment],
    person: impl Fn(usize) -> usize,
    style: Style,
    measure: &mut dyn FnMut(&str) -> f32,
    translated: &dyn Fn(&str) -> Option<String>,
) -> Vec<Line> {
    let mut groups: Vec<Vec<Source>> = vec![];
    for (part, tentative) in [(segments, false), (pending, true)] {
        for p in paragraphs(part, &person) {
            let source = |(i, &word): (usize, &&'a Word)| {
                let next = p.words.get(i + 1);
                Source {
                    word,
                    speaker: p.speaker,
                    tentative,
                    until: next.map_or(word.end, |n| n.start).max(word.start + 0.01),
                    space: next.is_some_and(|n| needs_space(&word.text, &n.text)),
                }
            };
            groups.push(p.words.iter().enumerate().map(source).collect());
        }
    }
    match style.pace {
        Pace::Script => {
            let mut out = vec![];
            let mut last = None;
            for group in groups {
                let turn = std::mem::replace(&mut last, group[0].speaker) != group[0].speaker;
                if let Some(speaker) = group[0].speaker.filter(|_| turn) {
                    out.push(Line::Heading { speaker, start: group[0].word.start });
                }
                flow(&group, style, measure, &mut out);
                let words: Vec<&Word> = group.iter().map(|s| s.word).collect();
                let translation: Vec<String> = sentences(&words).iter().filter_map(|s| translated(s)).collect();
                if !translation.is_empty() && !group[0].tentative {
                    wrap(&translation.join(" "), group[0].word.start, style.width, measure, &mut out);
                }
            }
            out
        }
        Pace::Timeline { one_lane } => {
            let mut all: Vec<Source> = groups.into_iter().flatten().collect();
            all.sort_by(|a, b| a.word.start.total_cmp(&b.word.start)); // two people can speak at once
            for i in 1..all.len() {
                let start = all[i].word.start;
                all[i - 1].until = start.max(all[i - 1].word.start + 0.01);
                all[i - 1].space = needs_space(&all[i - 1].word.text, &all[i].word.text);
            }
            let mut out = vec![];
            if one_lane {
                flow(&all, style, measure, &mut out);
            } else {
                grid(&all, style, measure, &mut out);
            }
            out
        }
    }
}

fn placed(s: &Source, x: f32, lane: usize, scale: f32) -> Placed {
    Placed {
        text: s.word.text.clone(),
        start: s.word.start,
        end: s.word.end,
        speaker: s.speaker,
        guess: s.word.guess,
        tentative: s.tentative,
        x,
        lane: lane as u8,
        scale,
    }
}

/// Words one after another, breaking lines where they're full.
fn flow(words: &[Source], style: Style, measure: &mut dyn FnMut(&str) -> f32, out: &mut Vec<Line>) {
    let zoom = style.size / 16.0;
    let script = style.pace == Pace::Script;
    let (per_second, longest_rest, min_scale) = match (script, style.waveform) {
        (true, false) => (0.0, f64::INFINITY, 1.0),
        (true, true) => (SCRIPT_SCALE * zoom, SCRIPT_REST, 1.0),
        (false, _) => (TIMELINE_SCALE * zoom, TIMELINE_REST, MIN_SCALE),
    };
    let space = measure(" ");
    let (mut line, mut pieces, mut x): (Vec<Placed>, Vec<Piece>, f32) = (vec![], vec![], 0.0);
    for s in words {
        let natural = measure(&s.word.text);
        let after = if s.space { space } else { 0.0 };
        let rest = s.until - s.word.end.max(s.word.start) > longest_rest;
        let sound_end = if rest { s.word.end.max(s.word.start + 0.01) } else { s.until };
        let sound = (sound_end - s.word.start) as f32 * per_second;
        let slot = ((natural + after) * min_scale).max(sound).min(style.width);
        if x + slot - after > style.width && !line.is_empty() {
            let (words, pieces) = (std::mem::take(&mut line), std::mem::take(&mut pieces));
            out.push(Line::Words { words, pieces, lanes: 1, paragraph_end: false });
            x = 0.0;
        }
        line.push(placed(s, x, 0, (slot / (natural + after)).min(1.0)));
        pieces.push(Piece { x: (x, x + slot), t: (s.word.start, sound_end), rest: false });
        x += slot;
        if rest {
            pieces.push(Piece { x: (x, x + REST_WIDTH * zoom), t: (sound_end, s.until), rest: true });
            x += REST_WIDTH * zoom;
        }
    }
    if !line.is_empty() {
        out.push(Line::Words { words: line, pieces, lanes: 1, paragraph_end: script });
    }
}

/// Lines of equal duration, words at their times.
fn grid(words: &[Source], style: Style, measure: &mut dyn FnMut(&str) -> f32, out: &mut Vec<Line>) {
    let Some(last) = words.last() else { return };
    let per_second = TIMELINE_SCALE * style.size / 16.0;
    let seconds = f64::from((style.width / per_second).max(1.0));
    let mut next = 0;
    let rows = (last.word.end.max(last.word.start) / seconds) as usize + 1;
    for row in 0..rows {
        let (from, to) = (row as f64 * seconds, (row + 1) as f64 * seconds);
        let mut ends: Vec<f32> = vec![];
        let mut line = vec![];
        while let Some(s) = words.get(next).filter(|s| s.word.start < to) {
            let width = measure(&s.word.text);
            let mut x = (((s.word.start - from).max(0.0)) as f32 * per_second).min((style.width - width).max(0.0));
            let lane = match ends.iter().position(|&e| e + LANE_SPACE <= x) {
                Some(lane) => lane,
                None if ends.len() < MAX_LANES => {
                    ends.push(0.0);
                    ends.len() - 1
                }
                None => {
                    // all busy: the one free first, pushed along
                    let lane = (0..ends.len()).min_by(|&a, &b| ends[a].total_cmp(&ends[b])).unwrap();
                    x = ends[lane] + LANE_SPACE;
                    lane
                }
            };
            ends[lane] = x + width;
            line.push(placed(s, x, lane, 1.0));
            next += 1;
        }
        if line.is_empty() {
            match out.last_mut() {
                Some(Line::Gap { to: end, .. }) => *end = to,
                _ => out.push(Line::Gap { from, to }),
            }
            continue;
        }
        let pieces = vec![Piece { x: (0.0, style.width), t: (from, to), rest: false }];
        out.push(Line::Words { words: line, pieces, lanes: ends.len() as u8, paragraph_end: false });
    }
}

/// Splits lines into columns no taller than `height`: ranges of lines, a heading kept with the line after it.
pub fn columns(lines: &[Line], height: f32, line_height: impl Fn(&Line) -> f32) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let (mut start, mut used) = (0, 0.0);
    for (i, line) in lines.iter().enumerate() {
        let mut needed = line_height(line);
        if let (Line::Heading { .. }, Some(next)) = (line, lines.get(i + 1)) {
            needed += line_height(next);
        }
        if used + needed > height && i > start {
            out.push(start..i);
            (start, used) = (i, 0.0);
        }
        used += line_height(line);
    }
    if start < lines.len() {
        out.push(start..lines.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten pixels a letter.
    fn lay(words: &[(&str, f64, f64, usize)], pace: Pace, waveform: bool, width: f32) -> Vec<Line> {
        let words = words.iter().map(|&(t, a, b, s)| Word { speaker: Some(s), ..Word::new(t, a, b) }).collect();
        let segment = Segment { words, ..Default::default() };
        let style = Style { pace, waveform, width, size: 16.0 };
        layout(&[segment], &[], |s| s, style, &mut |t| t.chars().count() as f32 * 10.0, &|_| None)
    }

    fn words(line: &Line) -> &[Placed] {
        match line {
            Line::Words { words, .. } => words,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn script_wraps_and_has_a_paragraph_per_turn() {
        let said = [("hola", 0.0, 0.5, 0), ("mundo", 0.5, 1.0, 0), ("adiós", 1.0, 1.5, 0), ("sí", 2.0, 2.2, 1)];
        let lines = lay(&said, Pace::Script, false, 110.0);
        assert!(matches!(lines[0], Line::Heading { speaker: 0, .. }));
        assert_eq!(words(&lines[1]).iter().map(|w| w.x).collect::<Vec<_>>(), [0.0, 50.0]);
        assert_eq!(words(&lines[2])[0].text, "adiós");
        assert!(matches!(lines[3], Line::Heading { speaker: 1, .. }));
        assert_eq!(lines.len(), 5);
    }

    #[test]
    fn with_the_waveform_slow_words_widen_and_pauses_fold() {
        let said = [("lento", 0.0, 2.0, 0), ("fin", 5.0, 5.2, 0)];
        let lines = lay(&said, Pace::Script, true, 900.0);
        let Line::Words { pieces, words, .. } = &lines[1] else { panic!() };
        assert_eq!(pieces[0].x, (0.0, 180.0));
        assert!(pieces[1].rest && pieces[1].t == (2.0, 5.0));
        assert_eq!(words[1].x, 198.0);
        assert_eq!(lines[1].time_at(90.0), Some(1.0));
        assert_eq!(lines[1].x_at(1.0), Some(90.0));
    }

    #[test]
    fn timeline_puts_words_at_their_times_and_folds_silence() {
        let said = [("uno", 0.0, 0.2, 0), ("dos", 0.1, 0.3, 0), ("tres", 35.0, 35.5, 0)];
        let lines = lay(&said, Pace::Timeline { one_lane: false }, true, 1100.0);
        assert_eq!(words(&lines[0]).iter().map(|w| (w.x, w.lane)).collect::<Vec<_>>(), [(0.0, 0), (11.0, 1)]);
        assert_eq!(lines[1], Line::Gap { from: 10.0, to: 30.0 });
        assert_eq!(words(&lines[2])[0].x, 550.0);
    }

    #[test]
    fn on_one_lane_words_are_squeezed_only_so_far() {
        let said = [("apretadas", 0.0, 0.1, 0), ("palabras", 0.1, 0.2, 0)];
        let lines = lay(&said, Pace::Timeline { one_lane: true }, true, 900.0);
        assert_eq!(words(&lines[0])[0].scale, MIN_SCALE);
        assert_eq!(words(&lines[0])[1].x, 75.0);
    }

    #[test]
    fn columns_keep_headings_with_their_words() {
        let said = [("uno.", 0.0, 1.0, 0), ("dos.", 1.0, 2.0, 1), ("tres.", 2.0, 3.0, 0)];
        let lines = lay(&said, Pace::Script, false, 500.0);
        assert_eq!(columns(&lines, 35.0, |_| 10.0), [0..2, 2..4, 4..6]);
        assert_eq!(columns(&lines, 45.0, |_| 10.0), [0..4, 4..6]);
    }

    #[test]
    fn a_translation_goes_under_its_paragraph() {
        let words = vec![Word::new("Hola.", 0.0, 1.0), Word::new("Adiós", 1.0, 2.0), Word::new("ya.", 2.0, 3.0)];
        let segment = Segment { words, ..Default::default() };
        let style = Style { pace: Pace::Script, waveform: false, width: 110.0, size: 16.0 };
        let translated = |s: &str| (s == "Adiós ya.").then(|| "Goodbye already".to_owned());
        let measure = &mut |t: &str| t.chars().count() as f32 * 10.0;
        let lines = layout(&[segment], &[], |s| s, style, measure, &translated);
        let notes: Vec<_> = lines
            .iter()
            .filter_map(|l| match l {
                Line::Translation { text, paragraph_end, .. } => Some((text.trim(), *paragraph_end)),
                _ => None,
            })
            .collect();
        assert_eq!(notes, [("Goodbye", false), ("already", true)]);
    }
}
