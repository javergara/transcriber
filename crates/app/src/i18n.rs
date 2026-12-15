//! Spanish if the system prefers it, English otherwise.
use std::sync::LazyLock;

static SPANISH: LazyLock<bool> = LazyLock::new(|| {
    let preferred = || {
        let first = objc2_foundation::NSLocale::preferredLanguages().firstObject();
        first.map(|l| l.to_string()).unwrap_or_default()
    };
    std::env::var("TRANSCRIBER_LANG").unwrap_or_else(|_| preferred()).starts_with("es")
});

/// The text for the system's language.
pub fn tr(spanish: &'static str, english: &'static str) -> &'static str {
    if *SPANISH { spanish } else { english }
}

/// Replaces `{}` in a translated text.
pub fn fill(text: &str, value: impl std::fmt::Display) -> String {
    text.replacen("{}", &value.to_string(), 1)
}

/// A file size, with the system language's decimal separator.
pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    let text = if mb >= 1000.0 { format!("{:.2} GB", mb / 1000.0) } else { format!("{mb:.0} MB") };
    if *SPANISH { text.replace('.', ",") } else { text }
}
