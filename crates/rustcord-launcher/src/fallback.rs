//! Keeps Discord on Phoenix.
//!
//! Discord's launcher counts Phoenix starts that never settle in
//! `phoenix\boot-state`; after a few it hands Discord over to the old
//! Electron app, writing `install-state\handoff.toml` (trigger
//! `boot_fallback`), and from then on starts that app. Closing Phoenix while
//! it starts, as installing does, counts the same as a crash. Rustcord
//! undoes that handoff and resets the count before every start, keeping a
//! copy of what it moved in Rustcord's `backup\fallback` folder.

use std::fs;
use std::path::Path;

use rustcord_shared::{log, paths};

/// Undoes a fallback to the Electron app and resets Phoenix's count of
/// unsettled starts. Whether anything changed.
pub fn keep_phoenix(discord: &Path) -> bool {
    let state = discord.join("install-state");
    let handoff = state.join("handoff.toml");
    let fell_back = fs::read_to_string(&handoff).is_ok_and(|t| t.contains("from = \"phoenix\""));
    let boot = discord.join("phoenix").join("boot-state");
    let counting = fs::read_to_string(&boot)
        .is_ok_and(|t| !t.contains("\"attempts\":0,") && t.contains("\"attempts\""));
    if !fell_back && !counting {
        return false;
    }
    let backup = paths::data_dir().join("backup").join("fallback");
    let _ = fs::create_dir_all(&backup);
    let mut moved = Vec::new();
    let mut set_aside = |from: &Path, name: &str| {
        if from.is_file()
            && fs::copy(from, backup.join(name)).is_ok()
            && fs::remove_file(from).is_ok()
        {
            moved.push(name.to_string());
        }
    };
    if fell_back {
        set_aside(&handoff, "handoff.toml");
        // The app's pending version, which the handoff made win.
        set_aside(&state.join("app.toml"), "app.toml");
    }
    set_aside(&boot, "boot-state");
    log::append_launch(&format!("event=fallback.cleared moved={}", moved.join(",")));
    !moved.is_empty()
}
