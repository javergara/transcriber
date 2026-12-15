use serde::{Deserialize, Serialize};

/// A recognised word, with its punctuation, and its time in the audio.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<usize>,
    /// The speaker is an early guess, for a sentence still being spoken.
    #[serde(default, skip)]
    pub guess: bool,
}

impl Word {
    pub fn new(text: impl Into<String>, start: f64, end: f64) -> Self {
        Self { text: text.into(), start, end, speaker: None, guess: false }
    }
}

/// An utterance, or a chunk of a long recording.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<Word>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

/// What the model returns for one piece of audio, timed from the start of that piece.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recognised {
    pub text: String,
    pub words: Vec<Word>,
    /// The decode hit its length limit or got stuck repeating itself.
    pub incomplete: bool,
}

impl Recognised {
    /// Placed in the recording, or `None` if nothing was said.
    pub fn into_segment(self, start: f64, end: f64, language: Option<String>) -> Option<Segment> {
        if self.text.trim().is_empty() {
            return None;
        }
        let mut words = self.words;
        for w in &mut words {
            w.start += start;
            w.end += start;
        }
        let mut segment = Segment { start, end, text: self.text.trim().to_owned(), words, language };
        if segment.words.is_empty() {
            segment.words = spread_words(&segment.text, start, end);
        } else {
            cover(&segment.text, &mut segment.words);
        }
        Some(segment)
    }
}

/// Widens words to all of the text: what the model didn't time (punctuation, a character here and there in Chinese or
/// Japanese) goes with the word before it.
fn cover(text: &str, words: &mut Vec<Word>) {
    let mut at = 0;
    let mut starts = vec![];
    words.retain(|w| {
        let found = text[at..].find(&w.text).map(|i| at + i);
        if let Some(i) = found {
            starts.push(if starts.is_empty() { 0 } else { i });
            at = i + w.text.len();
        }
        found.is_some()
    });
    starts.push(text.len());
    for (w, span) in words.iter_mut().zip(starts.windows(2)) {
        w.text = text[span[0]..span[1]].trim().to_owned();
    }
}

/// Words for text that could not be aligned: they share its time in proportion to their length. Where words aren't
/// written apart, a few characters at a time.
pub fn spread_words(text: &str, start: f64, end: f64) -> Vec<Word> {
    let pieces: Vec<String> = text
        .split_whitespace()
        .flat_map(|w| {
            let letters: Vec<char> = w.chars().collect();
            let size = if letters.iter().any(|&c| is_cjk(c)) { 4 } else { letters.len() };
            letters.chunks(size).map(|c| c.iter().collect()).collect::<Vec<_>>()
        })
        .collect();
    let total: usize = pieces.iter().map(|w| w.chars().count() + 1).sum();
    let mut t = start;
    pieces
        .into_iter()
        .map(|w| {
            let d = (w.chars().count() + 1) as f64 / total as f64 * (end - start).max(0.1);
            let word = Word::new(w, t, t + d * 0.85);
            t += d;
            word
        })
        .collect()
}

pub fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}')
}

/// Whether a space goes between two words (not in Chinese or Japanese).
pub fn needs_space(before: &str, after: &str) -> bool {
    !(before.chars().next_back().is_some_and(is_cjk) || after.chars().next().is_some_and(is_cjk))
}

pub fn join_words<'a>(words: impl IntoIterator<Item = &'a Word>) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && needs_space(&out, &w.text) {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

pub fn ends_sentence(text: &str) -> bool {
    text.trim_end().trim_end_matches(['"', '\'', '”', '’', ')', ']', '»']).ends_with(['.', '!', '?', '。', '！', '？'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_cover_all_of_the_text() {
        let words = vec![Word::new("小さい", 0.0, 1.0), Word::new("ほど", 1.0, 2.0), Word::new("気", 2.0, 3.0)];
        let r = Recognised { text: "が小さいほど、磁気。".into(), words, incomplete: false };
        let s = r.into_segment(10.0, 13.0, None).unwrap();
        assert_eq!(s.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["が小さい", "ほど、磁", "気。"]);
        assert_eq!(join_words(&s.words), s.text);
        assert_eq!(s.words[0].start, 10.0);
    }

    #[test]
    fn text_without_timings_is_spread_over_its_time() {
        let r = Recognised { text: "hola a todos".into(), ..Default::default() };
        let s = r.into_segment(5.0, 8.0, None).unwrap();
        assert_eq!(s.words.len(), 3);
        assert!(s.words[2].start > s.words[1].start && s.words[2].end <= 8.0);
    }
}
