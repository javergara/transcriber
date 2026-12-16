//! Titles, from the language model that comes with macOS.
use super::{c, taken};
use std::ffi::c_char;
use transcriber_core::title::Failure;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Ready,
    /// Apple Intelligence is turned off.
    Off,
    /// macOS is still downloading the model.
    Downloading,
    /// This Mac can't have it.
    Unsupported,
    /// It doesn't know the language.
    Language,
}

unsafe extern "C" {
    fn transcriber_title_status(language: *const c_char) -> i32;
    fn transcriber_title(language: *const c_char, text: *const c_char) -> *mut c_char;
}

/// Whether there can be titles, in a language or at all.
pub fn status(language: Option<&str>) -> Status {
    let language = language.map(c);
    // SAFETY: the string, if there's one, lives through the call, which doesn't keep it.
    match unsafe { transcriber_title_status(language.as_ref().map_or(std::ptr::null(), |l| l.as_ptr())) } {
        0 => Status::Ready,
        1 => Status::Off,
        2 => Status::Downloading,
        4 => Status::Language,
        _ => Status::Unsupported,
    }
}

/// What the model answers when asked for a title. Blocks; not for the main thread.
pub fn suggest(language: &str, text: &str) -> Result<String, Failure> {
    // SAFETY: the strings live through the call; `taken` copies what it returns, and frees it once.
    read(&unsafe { taken(transcriber_title(c(language).as_ptr(), c(text).as_ptr())) }.unwrap_or_default())
}

fn read(answer: &str) -> Result<String, Failure> {
    let answer: serde_json::Value = serde_json::from_str(answer).unwrap_or_default();
    match answer["title"].as_str() {
        Some(title) => Ok(title.into()),
        None if answer.get("tooLong").is_some() => Err(Failure::TooLong),
        None => Err(Failure::Other(answer["error"].as_str().unwrap_or("no answer").into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_told_from_a_failure() {
        assert_eq!(read(r#"{"title":"Presupuesto"}"#), Ok("Presupuesto".into()));
        assert_eq!(read(r#"{"tooLong":""}"#), Err(Failure::TooLong));
        assert_eq!(read(r#"{"error":"broke"}"#), Err(Failure::Other("broke".into())));
        assert_eq!(read(""), Err(Failure::Other("no answer".into())));
    }
}
