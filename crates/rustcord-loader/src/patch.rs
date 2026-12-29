//! Applies cached anchors to the Phoenix image. Runs in `DllMain` while
//! Phoenix is still suspended, so no Discord thread runs the patched code.
//!
//! Nothing here scans: if the cache is missing or was made from a different
//! `Discord.exe`, the loader patches nothing and says so in the log.

use std::path::Path;

use rustcord_hook::BytePatch;
use rustcord_shared::anchors::{self, Anchors};
use rustcord_shared::log;

/// Set to `1` to start Phoenix with the loader attached but no patches.
const SAFE_MODE_VAR: &str = "RUSTCORD_SAFE_MODE";

pub fn apply(exe: &Path, build: &str) {
    if std::env::var_os(SAFE_MODE_VAR).is_some_and(|v| v == "1") {
        log::append_loader("event=patch.skip reason=safe_mode");
        return;
    }
    // Needs no anchors, so it works on a Discord version not scanned yet.
    #[cfg(windows)]
    crate::video::install(image_base());
    let Some(anchors) = load(exe, build) else {
        return;
    };
    let base = image_base();
    reveal_host_page(base, &anchors);
    crate::settings::install(base, &anchors);
    #[cfg(windows)]
    crate::plugins::inbuilt::read_all::install(base, &anchors);
    #[cfg(windows)]
    crate::plugins::inbuilt::silent_typing::install(base, &anchors);
    #[cfg(windows)]
    crate::plugins::inbuilt::clean_urls::install(base, &anchors);
    #[cfg(windows)]
    crate::plugins::inbuilt::message_logger::install(base, &anchors);
    #[cfg(windows)]
    crate::badges::install(base, &anchors);
    #[cfg(windows)]
    crate::glass::install(base, &anchors);
    #[cfg(windows)]
    crate::themes::install(base, &anchors);
    // Each waits on a thread of its own, after the loader lock is let go.
    #[cfg(windows)]
    {
        crate::themes::watch();
        crate::window::start();
        crate::analytics::start(base);
    }
    crate::health::report(build);
    crate::updater::start();
    crate::addons::start();
}

fn load(exe: &Path, build: &str) -> Option<Anchors> {
    let path = anchors::cache_path(build);
    let Some(cached) = anchors::read(&path) else {
        log::append_loader(&format!(
            "event=patch.skip reason=no_cache path={}",
            path.display()
        ));
        crate::health::off("Everything", "this Discord version was not scanned");
        crate::health::report(build);
        return None;
    };
    let meta = std::fs::metadata(exe).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    if !cached.matches(build, meta.len(), modified) {
        log::append_loader("event=patch.skip reason=stale_cache");
        crate::health::off("Everything", "the scan is for another copy of this Discord version");
        crate::health::report(build);
        return None;
    }
    Some(cached)
}

/// Lowers every copy of `is_page_visible`'s range guard by one, so the last
/// gated page (Phoenix Dev) is always visible. Each copy is
/// checked before it is written; a mismatch leaves that copy alone.
fn reveal_host_page(base: usize, a: &Anchors) {
    if a.settings.guards.is_empty() {
        crate::health::off("Settings pages", "not found in this Discord version: page visibility");
        return;
    }
    for g in &a.settings.guards {
        let at = base + g.imm8() as usize;
        // SAFETY: the RVA came from scanning this exact file (size and time
        // checked) and Phoenix is suspended.
        let result = unsafe { BytePatch::apply(at, &[g.span], &[g.span - 1]) };
        match result {
            Ok(_) => log::append_loader(&format!(
                "event=patch.ok what=visibility_guard rva={:#x} span={}->{} page={}",
                g.imm8(),
                g.span,
                g.span - 1,
                a.settings.host_page.map_or(-1, i32::from)
            )),
            Err(e) => log::append_loader(&format!(
                "event=patch.fail what=visibility_guard rva={:#x} error={e}",
                g.imm8()
            )),
        }
    }
}

#[cfg(windows)]
fn image_base() -> usize {
    // SAFETY: a null name asks for the process's own executable.
    unsafe {
        windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(core::ptr::null()) as usize
    }
}

#[cfg(not(windows))]
fn image_base() -> usize {
    0
}
