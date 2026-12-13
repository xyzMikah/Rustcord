//! Rustcord's add-ons: the same `plugins.json` the website lists them from.
//! A little after Discord starts, Rustcord reads it and downloads every
//! theme in it (`"type": "theme"` with a `"file"`) into the themes folder,
//! where the Themes page shows it. Plugins come with Rustcord itself, so for
//! them the list is only what the website shows.

use rustcord_shared::{log, paths};

const SITE: &str = "https://xyzmikah.github.io/Rustcord/";
/// The website's "people use Rustcord" count: each PC adds one, once.
const COUNT: &str = "https://abacus.jasoncameron.dev/hit/xyzmikah-rustcord/users";

pub fn start() {
    let _ = std::thread::Builder::new()
        .name("rustcord-addons".into())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            count_once();
            match fetch() {
                Ok(0) => {}
                Ok(n) => {
                    log::append_loader(&format!("event=addons.themes new={n}"));
                    #[cfg(windows)]
                    crate::themes::refresh_later();
                }
                Err(e) => log::append_loader(&format!("event=addons.failed error={e}")),
            }
        });
}

/// Adds this PC to the website's count, the first time only. Nothing about
/// the PC or its user is sent.
fn count_once() {
    let marker = paths::data_dir().join("counted");
    if marker.exists() {
        return;
    }
    let temp = std::env::temp_dir().join("rustcord-addons");
    let _ = std::fs::create_dir_all(&temp);
    let reply = temp.join("count.json");
    if crate::net::download(COUNT, &reply).is_ok() {
        let _ = std::fs::write(&marker, "");
        log::append_loader("event=addons.counted");
    }
}

/// Downloads the list, then each theme in it that is new or changed; how
/// many changed.
fn fetch() -> Result<usize, String> {
    let temp = std::env::temp_dir().join("rustcord-addons");
    let _ = std::fs::create_dir_all(&temp);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let list = temp.join("plugins.json");
    crate::net::download(&format!("{SITE}plugins.json?t={stamp}"), &list)
        .map_err(|e| format!("list {e:#x}"))?;
    let text = std::fs::read_to_string(&list).map_err(|e| e.to_string())?;
    let entries: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let themes = paths::data_dir().join("themes");
    std::fs::create_dir_all(&themes).map_err(|e| e.to_string())?;
    let downloaded = paths::data_dir().join("addons");
    let _ = std::fs::create_dir_all(&downloaded);
    let mut changed = 0;
    for entry in &entries {
        if entry.get("type").and_then(|t| t.as_str()) != Some("theme") {
            continue;
        }
        let Some(file) = entry.get("file").and_then(|f| f.as_str()) else {
            continue;
        };
        // Only files of the site's own, named plainly.
        let Some(name) = file.rsplit('/').next().filter(|n| {
            !file.contains("..")
                && !file.contains(':')
                && (n.ends_with(".toml") || n.ends_with(".css"))
        }) else {
            continue;
        };
        let got = temp.join(name);
        if crate::net::download(&format!("{SITE}{file}?t={stamp}"), &got).is_err() {
            continue;
        }
        let new = std::fs::read(&got).unwrap_or_default();
        let target = themes.join(name);
        // The copy last downloaded: a theme that no longer matches it was
        // changed by its user, and stays as they made it.
        let kept = downloaded.join(name);
        let local = std::fs::read(&target).ok();
        let edited = local.is_some() && local != std::fs::read(&kept).ok();
        if new.is_empty() || edited || local.as_ref() == Some(&new) {
            continue;
        }
        std::fs::write(&target, &new).map_err(|e| e.to_string())?;
        let _ = std::fs::write(&kept, &new);
        changed += 1;
    }
    Ok(changed)
}
