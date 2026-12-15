//! The fonts there are, by family: GPUI only lists them style by style.
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSString};
use std::sync::LazyLock;

/// The families on this Mac, in order.
pub static HERE: LazyLock<Vec<String>> = LazyLock::new(|| {
    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        fn CTFontManagerCopyAvailableFontFamilyNames() -> *mut NSArray<NSString>;
    }
    // SAFETY: the call takes nothing and returns an array of strings that is ours to release, or null.
    let names = unsafe { Retained::from_raw(CTFontManagerCopyAvailableFontFamilyNames()) };
    let mut names: Vec<String> = names.iter().flat_map(|n| n.iter()).map(|n| n.to_string()).collect();
    names.retain(|n| !n.starts_with('.'));
    names.sort_by_key(|n| n.to_lowercase());
    names
});

/// The families in a font's file; none if it's damaged.
pub fn in_file(bytes: &[u8]) -> Vec<String> {
    let Ok(face) = ttf_parser::Face::parse(bytes, 0) else { return vec![] };
    let family = [ttf_parser::name_id::FAMILY, ttf_parser::name_id::TYPOGRAPHIC_FAMILY];
    let names = face.names().into_iter().filter(|n| family.contains(&n.name_id));
    let mut names: Vec<String> = names.filter_map(|n| n.to_string()).collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::{HERE, in_file};

    #[test]
    fn families_are_listed_as_they_are_asked_for() {
        for name in ["Menlo", "Charter", "Georgia"] {
            assert!(HERE.iter().any(|f| f == name), "{name}");
        }
        assert!(in_file(b"OTTO and nothing else").is_empty());
        if let Ok(font) = std::fs::read("/System/Library/Fonts/Supplemental/Georgia.ttf") {
            assert_eq!(in_file(&font), ["Georgia"]);
        }
    }
}
