//! What is built in: the icons (from Lucide, ISC licence), the themes and the skins. A skin's own icons go first.
use gpui_kit::{AssetSource, SharedString};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// Icons of the skins used so far, by path.
static FROM_SKINS: Mutex<Option<HashMap<String, Vec<u8>>>> = Mutex::new(None);

fn from_skins() -> MutexGuard<'static, Option<HashMap<String, Vec<u8>>>> {
    FROM_SKINS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Makes an icon available, and returns its path. Icons are cached by path once drawn, so one that changes needs another:
/// `stamp` tells one state of a skin from the next.
pub fn add_icon(stamp: u64, name: &str, svg: &[u8]) -> String {
    let path = format!("skin/{stamp:x}/{name}.svg");
    from_skins().get_or_insert_default().insert(path.clone(), svg.to_vec());
    path
}

pub fn has_icon(name: &str) -> bool {
    ICONS.iter().any(|i| i.0.strip_prefix("icons/").and_then(|n| n.strip_suffix(".svg")) == Some(name))
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("skin/") {
            return Ok(from_skins().as_ref().and_then(|all| all.get(path).cloned()).map(Cow::Owned));
        }
        match ICONS.iter().find(|i| i.0 == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(*bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}
