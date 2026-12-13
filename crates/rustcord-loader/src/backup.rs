//! Backup & Restore: Export Settings saves Rustcord's switches, QuickCSS and
//! theme files to one JSON file; Import Settings reads such a file back over
//! them. Each asks where with Windows' own file dialog.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rustcord_shared::{config, paths};
use serde::{Deserialize, Serialize};

use crate::notify;

#[derive(Serialize, Deserialize)]
struct Backup {
    /// Which Rustcord wrote it.
    rustcord: String,
    #[serde(default)]
    settings: BTreeMap<String, bool>,
    #[serde(default, rename = "quickCss")]
    quick_css: Option<String>,
    /// Theme files by name.
    #[serde(default)]
    themes: BTreeMap<String, String>,
}

pub fn export() {
    let _ = std::thread::Builder::new()
        .name("rustcord-backup".into())
        .spawn(|| {
            if let Err(e) = try_export() {
                notify::send("Couldn't export settings", &e);
            }
        });
}

pub fn import() {
    let _ = std::thread::Builder::new()
        .name("rustcord-backup".into())
        .spawn(|| {
            if let Err(e) = try_import() {
                notify::send("Couldn't import settings", &e);
            }
        });
}

fn themes_dir() -> PathBuf {
    paths::data_dir().join("themes")
}

fn try_export() -> Result<(), String> {
    let Some(to) = pick(true) else {
        return Ok(());
    };
    let themes = std::fs::read_dir(themes_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml" || x == "css"))
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?.to_owned();
            Some((name, std::fs::read_to_string(&p).ok()?))
        })
        .collect();
    let backup = Backup {
        rustcord: env!("CARGO_PKG_VERSION").into(),
        settings: config::read(&config::path()),
        quick_css: std::fs::read_to_string(paths::data_dir().join("quickCss.css")).ok(),
        themes,
    };
    let text = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    std::fs::write(&to, text).map_err(|e| e.to_string())?;
    notify::send(
        "Settings exported",
        &format!(
            "Saved to {}",
            to.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("the file")
        ),
    );
    Ok(())
}

fn try_import() -> Result<(), String> {
    let Some(from) = pick(false) else {
        return Ok(());
    };
    let text = std::fs::read_to_string(&from).map_err(|e| e.to_string())?;
    let backup: Backup = serde_json::from_str(&text)
        .map_err(|_| "That file isn't a Rustcord settings export.".to_string())?;
    let dir = themes_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, text) in &backup.themes {
        // Only a plain file name, inside the themes folder.
        let plain = std::path::Path::new(name)
            .file_name()
            .is_some_and(|n| n == name.as_str());
        if plain && (name.ends_with(".toml") || name.ends_with(".css")) {
            std::fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
        }
    }
    if let Some(css) = &backup.quick_css {
        std::fs::write(paths::data_dir().join("quickCss.css"), css).map_err(|e| e.to_string())?;
    }
    config::write(&config::path(), &backup.settings).map_err(|e| e.to_string())?;
    crate::toggles::replace_all(backup.settings);
    #[cfg(windows)]
    crate::themes::refresh_later();
    notify::send(
        "Settings imported",
        "Some settings take effect after you restart Discord.",
    );
    Ok(())
}

/// Windows' Save or Open dialog for a `.json` file; `None` if cancelled.
#[cfg(windows)]
fn pick(save: bool) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> = "Rustcord settings (*.json)\0*.json\0\0"
        .encode_utf16()
        .collect();
    let mut file = [0u16; 1024];
    if save {
        let name: Vec<u16> = "rustcord-settings.json".encode_utf16().collect();
        file[..name.len()].copy_from_slice(&name);
    }
    let ext: Vec<u16> = "json\0".encode_utf16().collect();
    let title: Vec<u16> = if save {
        "Export Rustcord settings\0"
    } else {
        "Import Rustcord settings\0"
    }
    .encode_utf16()
    .collect();
    // SAFETY: a zeroed dialog struct pointing at buffers that outlive the call.
    unsafe {
        let mut ofn: OPENFILENAMEW = core::mem::zeroed();
        ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = crate::backdrop::find_target();
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.lpstrDefExt = ext.as_ptr();
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            };
        let ok = if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        };
        if ok == 0 {
            return None;
        }
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(String::from_utf16_lossy(&file[..len])))
}

#[cfg(not(windows))]
fn pick(_save: bool) -> Option<PathBuf> {
    None
}
