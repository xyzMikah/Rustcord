//! The Updater page: Rustcord asks GitHub for its newest release a little
//! after Discord starts, then every few hours, and when Check for Updates is
//! pressed. A newer one is installed straight away with "Automatically
//! update" on (or when the button was pressed), by running its installer
//! with `--update`, which swaps Rustcord's files without closing Discord;
//! the new version runs from Discord's next start.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rustcord_shared::log;

use crate::{notify, toggles};

const LATEST: &str = "https://api.github.com/repos/xyzMikah/Rustcord/releases/latest";
const INSTALLER: &str =
    "https://github.com/xyzMikah/Rustcord/releases/latest/download/RustcordInstaller.exe";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// One check at a time.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The version already installed this session, waiting for a restart.
static INSTALLED: Mutex<Option<String>> = Mutex::new(None);
/// What the Updater page shows under Check for Updates.
static STATUS: Mutex<Status> = Mutex::new(Status::Idle);

/// The updater's state, for the Updater page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Nothing to show yet.
    Idle,
    /// Working: the words to show, with a moving bar.
    Busy(&'static str),
    /// Done: the words to show.
    Done(&'static str),
    /// A new version is in place, waiting for Discord to restart.
    Restart(&'static str),
    Failed(&'static str),
}

pub fn status() -> Status {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner())
}

fn set(status: Status) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status;
    crate::redraw::all_windows();
}

/// The newest release's notes, for "What's new": its version and lines.
static NOTES: Mutex<Option<(&'static str, &'static [&'static str])>> = Mutex::new(None);

/// What's new in the newest release, once Rustcord has asked GitHub.
pub fn notes() -> Option<(&'static str, &'static [&'static str])> {
    *NOTES.lock().unwrap_or_else(|e| e.into_inner())
}

/// A release's notes as plain lines: list items only, without Markdown.
fn note_lines(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")))
        .map(|l| l.replace("**", "").replace('`', ""))
        .collect()
}

fn words(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// Checks soon after start, then every six hours.
pub fn start() {
    let _ = std::thread::Builder::new()
        .name("rustcord-updater".into())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(5));
            loop {
                check(false);
                std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
            }
        });
}

/// Check for Updates.
pub fn check_now() {
    let _ = std::thread::Builder::new()
        .name("rustcord-updater".into())
        .spawn(|| check(true));
}

fn check(pressed: bool) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    set(Status::Busy("Checking for updates..."));
    let result = run(pressed);
    BUSY.store(false, Relaxed);
    if let Err(e) = result {
        set(Status::Failed(words(e.clone())));
        log::append_loader(&format!("event=update.failed error={e}"));
        if pressed {
            notify::send("Couldn't update Rustcord", &e);
        }
    }
}

fn run(pressed: bool) -> Result<(), String> {
    let latest = latest()?;
    let waiting = INSTALLED.lock().ok().and_then(|i| i.clone());
    if waiting.as_deref() == Some(latest.as_str()) {
        set(Status::Restart(words(format!(
            "Rustcord {latest} is installed. Restart Discord to start using it."
        ))));
        if pressed {
            notify::send(
                &format!("Rustcord {latest} is installed"),
                "Restart Discord to start using it.",
            );
        }
        return Ok(());
    }
    if !newer(&latest, CURRENT) {
        log::append_loader(&format!("event=update.none latest={latest}"));
        set(Status::Done(words(format!(
            "You're up to date: Rustcord {CURRENT} is the newest version."
        ))));
        if pressed {
            notify::send(
                "Rustcord is up to date",
                &format!("You have the newest version, {CURRENT}."),
            );
        }
        return Ok(());
    }
    if !pressed && !toggles::get("rc.autoUpdate") {
        set(Status::Done(words(format!(
            "Rustcord {latest} is out. Press Check for Updates to install it."
        ))));
        notify::send(
            &format!("Rustcord {latest} is out"),
            "Open Rustcord's Updater page and press Check for Updates to install it.",
        );
        return Ok(());
    }
    install(&latest)?;
    set(Status::Restart(words(format!(
        "Updated to Rustcord {latest}. Restart Discord to start using it."
    ))));
    log::append_loader(&format!("event=update.installed version={latest}"));
    if let Ok(mut i) = INSTALLED.lock() {
        *i = Some(latest.clone());
    }
    if pressed || toggles::get("rc.updateNotify") {
        notify::send(
            &format!("Rustcord updated to {latest}"),
            "Restart Discord to start using the new version.",
        );
    }
    Ok(())
}

/// The newest release's version, without its `v`.
fn latest() -> Result<String, String> {
    let dir = std::env::temp_dir().join("rustcord-update");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("latest.json");
    let _ = std::fs::remove_file(&file);
    // A fresh address each time: Windows would otherwise answer from its cache.
    crate::net::download(&format!("{LATEST}?t={}", stamp()), &file)
        .map_err(|_| "Couldn't reach GitHub. Check your internet connection.".to_string())?;
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let tag = json
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or("GitHub didn't say which version is newest.")?;
    let version = tag.trim_start_matches('v').to_owned();
    let body = json.get("body").and_then(|b| b.as_str()).unwrap_or("");
    let lines: Vec<&'static str> = note_lines(body).into_iter().map(words).collect();
    if let Ok(mut n) = NOTES.lock() {
        *n = Some((words(version.clone()), Box::leak(lines.into_boxed_slice())));
    }
    crate::redraw::all_windows();
    Ok(version)
}

/// Seconds since 1970, to make each address new.
fn stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether version `a` is newer than `b`, number by number.
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.split(['.', '-'])
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parts(a) > parts(b)
}

/// Downloads the newest installer and runs it with `--update`.
fn install(version: &str) -> Result<(), String> {
    set(Status::Busy(words(format!(
        "Downloading Rustcord {version}..."
    ))));
    let dir = std::env::temp_dir().join("rustcord-update");
    let exe = dir.join("RustcordInstaller.exe");
    let _ = std::fs::remove_file(&exe);
    crate::net::download(&format!("{INSTALLER}?t={}", stamp()), &exe)
        .map_err(|_| "Couldn't download the update.".to_string())?;
    set(Status::Busy(words(format!(
        "Installing Rustcord {version}..."
    ))));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let status = std::process::Command::new(&exe)
            .arg("--update")
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Couldn't start the update: {e}"))?;
        if !status.success() {
            return Err(
                "The update didn't install. Try again, or run the installer from the website."
                    .into(),
            );
        }
    }
    let _ = std::fs::remove_file(&exe);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::newer("0.1.1", "0.1.0"));
        assert!(super::newer("0.10.0", "0.9.9"));
        assert!(!super::newer("0.1.0", "0.1.0"));
        assert!(!super::newer("0.0.9", "0.1.0"));
    }

    #[test]
    fn notes() {
        let lines = super::note_lines("Intro\n\n- **Updates:** faster\n- Fixed `x`\nOutro");
        assert_eq!(lines, ["Updates: faster", "Fixed x"]);
    }
}
