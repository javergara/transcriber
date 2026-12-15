//! Words with their times, from whatever a model gives: words, pieces of words, or sentences.
use transcribe_cpp::{Segment, Token, Transcript};
use transcriber_core::types::{Word, is_cjk, spread_words};

fn seconds(ms: i64) -> f64 {
    ms as f64 / 1000.0
}

/// The words of a transcript; none if the model gives no times at all.
pub fn words(t: &Transcript) -> Vec<Word> {
    if !t.words.is_empty() {
        let word = |w: &transcribe_cpp::Word| Word::new(w.text.trim(), seconds(w.t0_ms), seconds(w.t1_ms));
        return t.words.iter().filter(|w| !w.text.trim().is_empty()).map(word).collect();
    }
    if !t.tokens.is_empty() && t.tokens.iter().any(|t| t.t1_ms > 0) {
        return from_tokens(&t.tokens);
    }
    if t.segments.iter().any(|s| s.t1_ms > s.t0_ms) {
        return from_segments(&t.segments);
    }
    vec![]
}

/// Puts pieces together: a word starts where a piece starts with a space, and at each Chinese or Japanese character.
fn from_tokens(tokens: &[Token]) -> Vec<Word> {
    let mut out: Vec<Word> = vec![];
    let mut space = true;
    for t in tokens {
        let text = t.text.replace('▁', " ");
        let piece = text.trim();
        if piece.is_empty() {
            space |= !text.is_empty();
            continue;
        }
        let starts = space || text.starts_with(char::is_whitespace) || piece.chars().next().is_some_and(is_cjk_letter);
        let (start, end) = (seconds(t.t0_ms), seconds(t.t1_ms));
        match out.last_mut().filter(|_| !starts) {
            Some(w) => {
                w.text.push_str(piece);
                w.end = end.max(w.end);
            }
            None => out.push(Word::new(piece, start, end)),
        }
        space = text.ends_with(char::is_whitespace);
    }
    out
}

/// Not the punctuation, which goes with the word before it.
fn is_cjk_letter(c: char) -> bool {
    is_cjk(c) && c.is_alphanumeric()
}

/// Words share the time of their sentence, by their length.
fn from_segments(segments: &[Segment]) -> Vec<Word> {
    segments.iter().flat_map(|s| spread_words(&s.text, seconds(s.t0_ms), seconds(s.t1_ms))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(text: &str, t0_ms: i64, t1_ms: i64) -> Token {
        Token { text: text.into(), t0_ms, t1_ms, ..Default::default() }
    }

    fn texts(words: &[Word]) -> Vec<&str> {
        words.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn pieces_make_words() {
        let t = Transcript {
            tokens: vec![
                token(" Ho", 0, 100),
                token("la", 100, 200),
                token(",", 200, 210),
                token("▁mun", 300, 400),
                token("do", 400, 500),
            ],
            ..Default::default()
        };
        let w = words(&t);
        assert_eq!(texts(&w), ["Hola,", "mundo"]);
        assert_eq!((w[0].start, w[0].end, w[1].start), (0.0, 0.21, 0.3));
    }

    #[test]
    fn chinese_is_split_by_character() {
        let t = Transcript {
            tokens: vec![token("你", 0, 100), token("好", 100, 200), token("。", 200, 300)],
            ..Default::default()
        };
        assert_eq!(texts(&words(&t)), ["你", "好。"]);
    }

    #[test]
    fn sentences_share_their_time() {
        let segment = Segment { text: " Hola a todos.".into(), t0_ms: 1000, t1_ms: 2000, ..Default::default() };
        let w = words(&Transcript { segments: vec![segment], ..Default::default() });
        assert_eq!(texts(&w), ["Hola", "a", "todos."]);
        assert!(w[0].start == 1.0 && w[2].end <= 2.0);
        assert!(words(&Transcript::default()).is_empty());
    }
}
