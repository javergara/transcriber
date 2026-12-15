//! Dates as people say them, in this computer's time.
use crate::i18n::tr;

#[derive(Clone, Copy)]
pub struct Local {
    pub year: i32,
    pub month: usize,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    /// Days since an arbitrary one.
    number: i64,
}

pub fn now() -> u64 {
    std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs())
}

pub fn local(seconds: u64) -> Local {
    let t = crate::platform::local_time(seconds);
    Local {
        year: t.year,
        month: t.month,
        day: t.day,
        hour: t.hour,
        minute: t.minute,
        number: (seconds as i64 + t.offset).div_euclid(86_400),
    }
}

const MONTHS: [(&str, &str); 12] = [
    ("enero", "January"),
    ("febrero", "February"),
    ("marzo", "March"),
    ("abril", "April"),
    ("mayo", "May"),
    ("junio", "June"),
    ("julio", "July"),
    ("agosto", "August"),
    ("septiembre", "September"),
    ("octubre", "October"),
    ("noviembre", "November"),
    ("diciembre", "December"),
];

fn month(m: usize) -> &'static str {
    tr(MONTHS[m % 12].0, MONTHS[m % 12].1)
}

/// The heading a transcript goes under in the library.
pub fn group(at: u64, now: u64) -> String {
    let (d, today) = (local(at), local(now));
    match today.number - d.number {
        ..=0 => tr("Hoy", "Today").into(),
        1 => tr("Ayer", "Yesterday").into(),
        2..=6 => tr("Últimos 7 días", "Last 7 days").into(),
        7..=30 => tr("Últimos 30 días", "Last 30 days").into(),
        _ => {
            let name = month(d.month);
            let name = name[..1].to_uppercase() + &name[1..];
            if d.year == today.year { name } else { format!("{name} {}", d.year) }
        }
    }
}

pub fn time(at: u64) -> String {
    let d = local(at);
    format!("{}:{:02}", d.hour, d.minute)
}

/// "15 de diciembre, 13:40".
pub fn full(at: u64) -> String {
    let d = local(at);
    let day = match tr("es", "en") {
        "es" => format!("{} de {}", d.day, month(d.month)),
        _ => format!("{} {}", month(d.month), d.day),
    };
    format!("{day}, {}", time(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_go_back_in_time() {
        let noon = 1_797_336_000; // mid-December 2026
        let day = 86_400;
        let es = |back: u64| group(noon - back * day, noon);
        assert_eq!(es(0), tr("Hoy", "Today"));
        assert_eq!(es(1), tr("Ayer", "Yesterday"));
        assert_eq!(
            (es(3), es(20)),
            (tr("Últimos 7 días", "Last 7 days").into(), tr("Últimos 30 días", "Last 30 days").into())
        );
        assert!(es(60).starts_with(tr("Octubre", "October")) && es(700).ends_with("2025"));
    }
}
