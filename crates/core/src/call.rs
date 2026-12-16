//! A call heard from both ends: what the others say, and what the user says into their microphone. They're transcribed
//! apart, and put together by time.
use crate::types::Segment;

/// Puts a segment among the others by when it starts: the two ends are finished in no particular order.
pub fn insert(segments: &mut Vec<Segment>, new: Segment) {
    let at = segments.partition_point(|s| s.start <= new.start);
    segments.insert(at, new);
}

/// How far apart the same sound can be timed at each end, in seconds.
const APART: f64 = 1.5;
/// Fewer words than this are said by two people at once all the time: "yes", "thank you".
const FEWEST: usize = 4;
const SHARE: f64 = 0.75;

/// Whether what the microphone heard is only what the others were saying just then, out of the speakers.
pub fn is_echo<'a>(mine: &Segment, theirs: impl IntoIterator<Item = &'a Segment>) -> bool {
    let plain = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let said: Vec<String> = mine.words.iter().map(|w| plain(&w.text)).filter(|w| !w.is_empty()).collect();
    if said.len() < FEWEST {
        return false;
    }
    let near = |start: f64, end: f64| start < mine.end + APART && end > mine.start - APART;
    let theirs = theirs.into_iter().filter(|s| near(s.start, s.end)).flat_map(|s| &s.words);
    let theirs: Vec<String> = theirs.filter(|w| near(w.start, w.end)).map(|w| plain(&w.text)).collect();
    // the longest run of words in common, in order, with others in between
    let mut row = vec![0; theirs.len() + 1];
    for a in &said {
        let mut before = 0;
        for (j, b) in theirs.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if a == b { before + 1 } else { above.max(row[j]) };
            before = above;
        }
    }
    f64::from(row[theirs.len()]) >= SHARE * said.len() as f64
}

#[cfg(test)]
mod tests {
    use super::{insert, is_echo};
    use crate::types::{Segment, spread_words};

    fn said(text: &str, start: f64, end: f64) -> Segment {
        Segment { start, end, text: text.into(), words: spread_words(text, start, end), language: None }
    }

    #[test]
    fn what_was_said_first_goes_first() {
        let mut all = vec![];
        for s in [said("b", 2.0, 5.0), said("a", 0.0, 9.0), said("c", 3.0, 4.0), said("d", 3.0, 9.0)] {
            insert(&mut all, s);
        }
        assert_eq!(all.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn the_others_out_of_the_speakers_arent_the_user() {
        let theirs = [said("Buenos días a todos, hoy revisamos el presupuesto.", 10.0, 14.0)];
        assert!(is_echo(&said("buenos días a todos hoy revisamos presupuesto", 10.2, 14.2), &theirs));
        assert!(is_echo(&said("Todos hoy revisamos el.", 11.2, 13.0), &theirs)); // part of it
        assert!(!is_echo(&said("Yo creo que el presupuesto está mal hecho.", 11.0, 14.0), &theirs));
        assert!(!is_echo(&said("Buenos días.", 10.0, 11.0), &theirs)); // anyone says that
        // the same words at another time are a quote
        assert!(!is_echo(&said("Buenos días a todos, hoy revisamos el presupuesto.", 30.0, 34.0), &theirs));
        assert!(!is_echo(&said("Buenos días a todos, hoy revisamos.", 10.0, 14.0), &[]));
    }
}
