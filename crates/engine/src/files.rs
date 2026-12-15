//! What the app keeps on disk: under `~/Library/Application Support/Transcriber` on macOS, `%APPDATA%\Transcriber` on
//! Windows.
use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

pub fn folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("TRANSCRIBER_HOME") {
        return dir.into();
    }
    let home = std::env::home_dir().unwrap_or_default();
    if cfg!(windows) {
        let roaming = std::env::var_os("APPDATA").map_or_else(|| home.join("AppData").join("Roaming"), Into::into);
        return roaming.join("Transcriber");
    }
    home.join("Library/Application Support/Transcriber")
}

/// Reads a JSON file; the default if it isn't there. One that can't be read is put aside, not overwritten.
pub fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    let path = folder().join(name);
    let Ok(bytes) = std::fs::read(&path) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        eprintln!("{}: {e}", path.display());
        let _ = std::fs::rename(&path, path.with_extension("unreadable"));
        T::default()
    })
}

pub fn save<T: Serialize>(name: &str, value: &T) -> Result<()> {
    write(&folder().join(name), &serde_json::to_vec(value)?)
}

/// Replaces a file in one step, so that a crash can't leave half of it.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let folder = path.parent().context("no folder")?;
    std::fs::create_dir_all(folder)?;
    let partial = path.with_extension("tmp");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, path)?;
    Ok(())
}

/// The size of a folder, with all it contains.
pub fn size_of(folder: &Path) -> u64 {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .map(|f| match f.metadata() {
            Ok(m) if m.is_dir() => size_of(&f.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}
