//! Plain text, SRT subtitles and JSON.
use crate::types::{Segment, Word, ends_sentence, join_words};
use serde_json::{Map, Value, json};

/// A stretch of words by one speaker (or one sentence-like run, with no speakers).
pub struct Paragraph<'a> {
    pub speaker: Option<usize>,
    pub words: Vec<&'a Word>,
}

const PARAGRAPH_WORDS: usize = 60;

/// Words as paragraphs: a new one for each speaker, after a long pause, or at a sentence end once it's long.
pub fn paragraphs(segments: &[Segment], person: impl Fn(usize) -> usize) -> Vec<Paragraph<'_>> {
    let mut out: Vec<Paragraph> = vec![];
    for w in segments.iter().flat_map(|s| &s.words) {
        let speaker = w.speaker.map(&person);
        let fresh = out.last().is_none_or(|p| {
            let last = p.words[p.words.len() - 1];
            p.speaker != speaker
                || (ends_sentence(&last.text) && (w.start - last.end > 2.0 || p.words.len() >= PARAGRAPH_WORDS))
        });
        if fresh {
            out.push(Paragraph { speaker, words: vec![] });
        }
        out.last_mut().unwrap().words.push(w);
    }
    out
}

pub fn text(segments: &[Segment], person: impl Fn(usize) -> usize, name: impl Fn(usize) -> String) -> String {
    let mut last = None;
    paragraphs(segments, person)
        .iter()
        .map(|p| {
            let words = join_words(p.words.iter().copied());
            let turn = std::mem::replace(&mut last, p.speaker) != p.speaker;
            p.speaker.filter(|_| turn).map_or(words.clone(), |s| format!("{}: {words}", name(s)))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn cues(segments: &[Segment]) -> Vec<(f64, f64, String)> {
    let mut out = vec![];
    for s in segments {
        let mut cue: Vec<&Word> = vec![];
        let mut flush = |cue: &mut Vec<&Word>| {
            if let (Some(a), Some(b)) = (cue.first(), cue.last()) {
                out.push((a.start, b.end, join_words(cue.iter().copied())));
            }
            cue.clear();
        };
        for w in &s.words {
            if let (Some(first), Some(last)) = (cue.first(), cue.last()) {
                let length = join_words(cue.iter().copied()).chars().count() + 1 + w.text.chars().count();
                let other = w.speaker != last.speaker;
                if other || w.end - first.start > 6.0 || length > 84 || w.start - last.end > 1.0 {
                    flush(&mut cue);
                }
            }
            cue.push(w);
            if ends_sentence(&w.text) && w.end - cue[0].start > 1.5 {
                flush(&mut cue);
            }
        }
        flush(&mut cue);
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0)); // two people can speak at once
    out
}

fn srt_time(t: f64) -> String {
    let ms = (t * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn srt(segments: &[Segment]) -> String {
    cues(segments)
        .iter()
        .enumerate()
        .map(|(i, (a, b, t))| format!("{}\n{} --> {}\n{t}\n", i + 1, srt_time(*a), srt_time(*b)))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn json(segments: &[Segment], speakers: &[(usize, String)]) -> String {
    let text = segments.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
    let mut out = json!({ "text": text, "segments": segments });
    if !speakers.is_empty() {
        let names: Map<String, Value> =
            speakers.iter().map(|(i, n)| (i.to_string(), Value::from(n.as_str()))).collect();
        out["speakers"] = names.into();
    }
    serde_json::to_string_pretty(&out).expect("plain data serialises")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(words: &[(&str, f64, f64, usize)]) -> Segment {
        let words: Vec<Word> =
            words.iter().map(|&(t, a, b, s)| Word { speaker: Some(s), ..Word::new(t, a, b) }).collect();
        Segment { start: 0.0, end: 9.0, text: join_words(&words), words, language: None }
    }

    #[test]
    fn srt_breaks_at_sentences_pauses_and_speakers() {
        let s = said(&[("Hola", 0.0, 1.0, 0), ("mundo.", 1.0, 2.0, 0), ("Sí", 2.1, 2.4, 1), ("claro", 4.0, 4.5, 1)]);
        assert_eq!(
            srt(&[s]),
            "1\n00:00:00,000 --> 00:00:02,000\nHola mundo.\n\n2\n00:00:02,100 --> 00:00:02,400\nSí\n\n\
             3\n00:00:04,000 --> 00:00:04,500\nclaro\n"
        );
        assert_eq!(srt_time(3661.5), "01:01:01,500");
    }

    #[test]
    fn text_has_a_paragraph_per_turn() {
        let s = said(&[("Hola.", 0.0, 1.0, 0), ("Sí.", 1.0, 2.0, 1)]);
        assert_eq!(text(&[s], |i| i, |i| format!("P{i}")), "P0: Hola.\n\nP1: Sí.");
    }

    #[test]
    fn japanese_has_no_spaces() {
        let words = [Word::new("星の", 0.0, 1.0), Word::new("活性", 1.0, 2.0)];
        assert_eq!(join_words(&words), "星の活性");
    }

    #[test]
    fn json_names_speakers() {
        let v: Value = serde_json::from_str(&json(&[said(&[("Hola", 0.0, 1.0, 0)])], &[(0, "Ana".into())])).unwrap();
        assert_eq!(v["speakers"]["0"], "Ana");
        assert_eq!(v["segments"][0]["words"][0]["text"], "Hola");
    }
}
