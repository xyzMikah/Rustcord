//! Rustcord's saved settings: `%LOCALAPPDATA%\Rustcord\settings.txt`, one
//! `key=true|false` per line.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub type Flags = BTreeMap<String, bool>;

#[must_use]
pub fn path() -> PathBuf {
    crate::paths::data_dir().join("settings.txt")
}

/// A missing file, or a line that is not `key=bool`, means "off".
#[must_use]
pub fn read(path: &Path) -> Flags {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            Some((key.to_owned(), value.trim().parse().ok()?))
        })
        .collect()
}

pub fn write(path: &Path, flags: &Flags) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text: String = flags.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    // Write then rename, so a reader never sees half a file.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}
