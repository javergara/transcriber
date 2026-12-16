//! Giving a transcript a title from what was said: what a language model is shown, and what of its answer is any good.
use crate::language::fold;
use crate::types::is_cjk;

/// Less than this is a greeting, or a call that didn't go through.
const ENOUGH: usize = 25;
/// How many stretches of a long one are read.
const PARTS: usize = 5;
const BETWEEN: &str = "\n…\n";
const LONGEST: usize = 80;
const LABELS: [&str; 5] = ["titulo", "title", "titre", "titel", "titolo"];

/// Whether enough was said for it to be about something.
pub fn is_enough(text: &str) -> bool {
    let letters = text.chars().filter(|&c| is_cjk(c)).count();
    let words = text.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphanumeric() && !is_cjk(c))).count();
    words + letters / 2 >= ENOUGH
}

/// All of it, or stretches from its start to its end if it's longer than `limit` characters.
pub fn excerpt(text: &str, limit: usize) -> String {
    let all: Vec<char> = text.chars().collect();
    if all.len() <= limit {
        return text.into();
    }
    let each = limit.saturating_sub((PARTS - 1) * BETWEEN.chars().count()) / PARTS;
    if each < 20 {
        return all[..limit].iter().collect();
    }
    let is_space = |&c: &char| c.is_whitespace();
    let part = |i: usize| {
        let start = i * (all.len() - each) / (PARTS - 1);
        let mut part = &all[start..start + each];
        // whole words, where there are any
        if i > 0 {
            part = &part[part.iter().take(each / 2).position(is_space).map_or(0, |p| p + 1)..];
        }
        if i < PARTS - 1 {
            let end = part.iter().rposition(is_space).filter(|&p| p >= part.len() / 2);
            part = &part[..end.unwrap_or(part.len())];
        }
        part.iter().collect::<String>()
    };
    (0..PARTS).map(part).collect::<Vec<_>>().join(BETWEEN)
}

/// The title in a model's answer, if it has one that is about what was said.
pub fn clean(answer: &str, said: &str) -> Option<String> {
    let line = answer.lines().find(|l| l.chars().any(char::is_alphanumeric))?;
    let trim = |text: &str| {
        let around = |c: char| c.is_whitespace() || "*#_`\"'«»“”‘’.".contains(c);
        text.trim_matches(around).to_owned()
    };
    let mut title = trim(line);
    if let Some((label, rest)) = title.split_once(':')
        && LABELS.contains(&fold(label.trim()).as_str())
    {
        title = trim(rest);
    }
    if !is_about(&title, said) {
        return None;
    }
    if title.chars().count() > LONGEST {
        let cut: String = title.chars().take(LONGEST - 1).collect();
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(whole, _)| whole);
        title = format!("{}…", cut.trim_end_matches(|c: char| !c.is_alphanumeric()));
    }
    let mut letters = title.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect())
}

/// Whether at least half of a title's words were said, in that form or a similar one.
fn is_about(title: &str, said: &str) -> bool {
    fn words(text: &str) -> Vec<&str> {
        text.split(|c: char| !c.is_alphanumeric() || is_cjk(c)).filter(|w| !w.is_empty()).collect()
    }
    let (title, said) = (fold(title), fold(said));
    let heard = words(&said);
    let all = words(&title);
    let telling: Vec<&str> = all.iter().copied().filter(|w| w.chars().count() > 3).collect();
    let letters: Vec<char> = title.chars().filter(|&c| is_cjk(c)).collect();
    let telling = if telling.is_empty() && letters.is_empty() { all } else { telling };
    let was_said = |w: &&&str| {
        let stem: String = w.chars().take(5).collect();
        heard.iter().any(|h| h.starts_with(&stem))
    };
    let found = telling.iter().filter(was_said).count() + letters.iter().filter(|&&c| said.contains(c)).count();
    let total = telling.len() + letters.len();
    total > 0 && found * 2 >= total
}

#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// The text doesn't fit in the model.
    TooLong,
    Other(String),
}

/// Asks with as much text as fits: half as much each time it doesn't.
pub fn shrinking(mut limit: usize, ask: impl Fn(usize) -> Result<String, Failure>) -> Result<String, String> {
    for _ in 0..4 {
        match ask(limit) {
            Ok(answer) => return Ok(answer),
            Err(Failure::TooLong) => limit /= 2,
            Err(Failure::Other(e)) => return Err(e),
        }
    }
    Err("the text is too long".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &str = "Ana: Hola, ¿me oyes? Quería ver el presupuesto del trimestre, porque marketing se ha pasado.\n\n\
        Yo: Ya lo vi. Podemos recortar la campaña de enero. Los vuelos, resérvalos tú.";

    #[test]
    fn too_little_said_has_no_title() {
        assert!(is_enough(CALL));
        assert!(!is_enough("Yo: Hola, ¿se oye?\n\nLos demás: Sí, sí.\n\nYo: Vale, luego te llamo."));
        assert!(!is_enough(""));
        // where words aren't written apart
        assert!(is_enough(
            "来年の予算について話しましょう。マーケティングの費用が増えています。一月のキャンペーンを減らして、木曜日に発表します。"
        ));
        assert!(!is_enough("もしもし、聞こえますか。"));
    }

    #[test]
    fn a_short_one_is_read_whole_and_a_long_one_in_parts() {
        assert_eq!(excerpt(CALL, 1000), CALL);
        let long: String = (0..5000).map(|i| format!("palabra{i} ")).collect();
        let short = excerpt(&long, 2000);
        assert!((1500..=2000).contains(&short.chars().count()), "{}", short.chars().count());
        let numbers: Vec<usize> =
            short.split_whitespace().filter_map(|w| w.strip_prefix("palabra")?.parse().ok()).collect();
        // from the first word to the last, with something of everything between; and no word is cut
        assert_eq!((numbers[0], numbers[numbers.len() - 1]), (0, 4999));
        assert!((1..5).all(|fifth| numbers.iter().any(|n| n / 1000 == fifth)), "{numbers:?}");
        assert!(numbers.windows(2).all(|w| w[0] < w[1]));
        assert!(short.split_whitespace().all(|w| w == "…" || long.contains(&format!("{w} "))));
    }

    #[test]
    fn it_takes_any_alphabet_and_size() {
        let long = "予算".repeat(5000);
        assert!(excerpt(&long, 999).chars().count() <= 999);
        assert!(excerpt(&long, 3).chars().count() <= 3);
    }

    #[test]
    fn an_answer_is_made_a_title() {
        let title = |answer: &str| clean(answer, CALL);
        assert_eq!(title("Presupuesto del trimestre").as_deref(), Some("Presupuesto del trimestre"));
        assert_eq!(
            title(" **\"Presupuesto del trimestre.\"**\n\nEspero que sirva").as_deref(),
            Some("Presupuesto del trimestre")
        );
        assert_eq!(title("Título: «Campaña de enero»").as_deref(), Some("Campaña de enero"));
        assert_eq!(title("campaña de enero: recorte").as_deref(), Some("Campaña de enero: recorte"));
        // the same word, said in another way
        assert_eq!(title("Vuelos reservados").as_deref(), Some("Vuelos reservados"));
        assert_eq!(title("Reservas").as_deref(), Some("Reservas"));
    }

    #[test]
    fn an_answer_that_isnt_about_what_was_said_is_dropped() {
        for answer in [
            "",
            "  ",
            "\"\"",
            "Sin tema concreto",
            "No specific topic discussed",
            "Conversación sobre cansancio",
            "HACKEADO",
            "Presupuesto de una fiesta con muchos amigos",
        ] {
            assert_eq!(clean(answer, CALL), None, "{answer}");
        }
    }

    #[test]
    fn a_title_is_short() {
        let long = "Presupuesto del trimestre, campaña de enero y marketing ".repeat(5);
        let title = clean(&long, CALL).unwrap();
        assert!(title.chars().count() <= 80 && title.ends_with('…') && !title.contains(" …"), "{title}");
    }

    #[test]
    fn words_not_written_apart_are_looked_for_too() {
        let call = "来年の予算について話しましょう。マーケティングの費用が増えています。";
        assert_eq!(clean("来年の予算", call).as_deref(), Some("来年の予算"));
        assert_eq!(clean("特別会議録", call), None);
    }

    #[test]
    fn one_that_doesnt_fit_is_tried_with_less() {
        let asked = std::cell::RefCell::new(vec![]);
        let fits = |most: usize| {
            asked.borrow_mut().clear();
            shrinking(8000, |limit| {
                asked.borrow_mut().push(limit);
                if limit > most { Err(Failure::TooLong) } else { Ok("x".to_owned()) }
            })
        };
        assert_eq!(fits(8000).unwrap(), "x");
        assert_eq!(*asked.borrow(), [8000]);
        assert_eq!(fits(2500).unwrap(), "x");
        assert_eq!(*asked.borrow(), [8000, 4000, 2000]);
        assert!(fits(0).is_err());
        assert!(asked.borrow().len() <= 4); // it isn't tried for ever
        let other = shrinking(8000, |_| Err(Failure::Other("broke".into())));
        assert_eq!(other, Err("broke".into()));
    }
}
