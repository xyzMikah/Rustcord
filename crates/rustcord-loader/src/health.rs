//! Which features could not start, for the log and the user.
//!
//! A Discord update can change what a feature hooks. That feature then stays
//! off, the others run, and one notification names what is off. Every reason
//! is in `loader.log` as `event=feature.off`.

use std::sync::Mutex;

use rustcord_hook::Detour;
use rustcord_shared::{log, paths};

/// Features that are off, once each.
static OFF: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Records that `feature` could not start.
pub fn off(feature: &'static str, why: &str) {
    log::append_loader(&format!("event=feature.off feature=\"{feature}\" why=\"{why}\""));
    if let Ok(mut off) = OFF.lock()
        && !off.contains(&feature)
    {
        off.push(feature);
    }
}

/// An anchor, or `None` after recording that `feature` is off without it.
pub fn need(feature: &'static str, what: &str, rva: Option<u32>) -> Option<usize> {
    if rva.is_none() {
        off(feature, &format!("not found in this Discord version: {what}"));
    }
    rva.map(|r| r as usize)
}

/// Sends `at` to `hook` and returns the way to the original, or records that
/// `feature` is off.
///
/// # Safety
/// `at` is the start of a Phoenix function with `hook`'s ABI, and no thread
/// runs it now.
pub unsafe fn hook(feature: &'static str, what: &str, at: usize, hook: usize) -> Option<usize> {
    // SAFETY: as above.
    match unsafe { Detour::install(at, hook) } {
        Ok(detour) => {
            let original = detour.trampoline;
            core::mem::forget(detour);
            Some(original)
        }
        Err(e) => {
            off(feature, &format!("could not hook {what}: {e}"));
            None
        }
    }
}

/// Tells the user what is off: once for each Discord version and list.
pub fn report(build: &str) {
    let names = match OFF.lock() {
        Ok(off) if !off.is_empty() => off.join(", "),
        _ => return,
    };
    let told = paths::data_dir().join("features-off.txt");
    let now = format!("{build}: {names}");
    if std::fs::read_to_string(&told).is_ok_and(|t| t == now) {
        return;
    }
    let _ = std::fs::write(&told, &now);
    crate::notify::send(
        "Some of Rustcord is off",
        &format!("Discord {build} changed. Rustcord needs an update for: {names}"),
    );
}
