//! What macOS does with language on this Mac: translating, and titles.
pub mod title;

use anyhow::{Result, bail};
use std::ffi::{CStr, CString, c_char};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Installed,
    /// macOS can download it.
    Available,
    Unsupported,
}

unsafe extern "C" {
    fn transcriber_translation_status(from: *const c_char, to: *const c_char) -> i32;
    fn transcriber_translate(from: *const c_char, to: *const c_char, json: *const c_char) -> *mut c_char;
    fn transcriber_free(text: *mut c_char);
    fn transcriber_download_languages(from: *const c_char, to: *const c_char);
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("has no zeros")
}

/// A text that the Swift side made: copied, and freed by the side that made it.
///
/// # Safety
/// It must be null, or come from that side and not have been freed.
unsafe fn taken(out: *mut c_char) -> Option<String> {
    if out.is_null() {
        return None;
    }
    // SAFETY: as the caller promises.
    unsafe {
        let text = CStr::from_ptr(out).to_string_lossy().into_owned();
        transcriber_free(out);
        Some(text)
    }
}

/// Whether one language can be translated to another. Blocks; not for the main thread.
pub fn status(from: &str, to: &str) -> Status {
    // SAFETY: both strings live through the call, which keeps neither.
    match unsafe { transcriber_translation_status(c(from).as_ptr(), c(to).as_ptr()) } {
        0 => Status::Installed,
        1 => Status::Available,
        _ => Status::Unsupported,
    }
}

/// Translates texts with installed languages. Blocks; not for the main thread.
pub fn translate(from: &str, to: &str, texts: &[String]) -> Result<Vec<String>> {
    let json = c(&serde_json::to_string(texts)?);
    // SAFETY: the strings live through the call; `taken` copies what it returns, and frees it once.
    let out = unsafe { taken(transcriber_translate(c(from).as_ptr(), c(to).as_ptr(), json.as_ptr())) };
    let Some(out) = out else { bail!("no translation") };
    let mut out: serde_json::Value = serde_json::from_str(&out)?;
    if let Some(e) = out["error"].as_str() {
        bail!("{e}");
    }
    Ok(serde_json::from_value(out["texts"].take())?)
}

/// Has macOS offer to download two languages, in a window of its own. Only from the main thread.
pub fn download(from: &str, to: &str) {
    // SAFETY: the strings are copied during the call.
    unsafe { transcriber_download_languages(c(from).as_ptr(), c(to).as_ptr()) }
}
