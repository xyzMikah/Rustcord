//! Puts the shim back whenever Discord replaces it. This runs in its own
//! process, because once the shim is gone nothing loads Rustcord into Discord.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use crate::error::Result;
use crate::shim::{self, Changed};

/// Command-line argument that makes the shim watch instead of start Discord.
pub const WATCH_ARG: &str = "--rustcord-watch";

type Stamp = Option<(u64, SystemTime)>;

fn stamp(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// What the watcher remembers about Discord's launcher between looks.
#[derive(Default)]
pub struct Watcher {
    seen: Stamp,
    checked: Stamp,
}

impl Watcher {
    /// Looks at the launcher once. A new file is acted on only when it is
    /// unchanged at the next look, so a launcher Discord is still writing is
    /// never taken as its original.
    pub fn look(&mut self, discord: &Path, shim: &Path) -> Result<Changed> {
        let launcher = discord.join(shim::LAUNCHER);
        let now = stamp(&launcher);
        if now.is_none() || now == self.checked {
            return Ok(Changed::Nothing);
        }
        if now != self.seen {
            self.seen = now;
            return Ok(Changed::Nothing);
        }
        if shim::is_shim(&launcher)? {
            self.checked = now;
            return Ok(Changed::Nothing);
        }
        shim::put_shim(discord, shim)?;
        Ok(Changed::Installed)
    }
}

/// Watches until Rustcord is uninstalled or updated. Returns at once if a
/// watcher is already running.
#[cfg(windows)]
pub fn run() {
    use std::time::Duration;

    use rustcord_shared::{log, paths};
    use windows_sys::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};

    let name: Vec<u16> = "Local\\RustcordWatch\0".encode_utf16().collect();
    // SAFETY: a NUL-terminated name and default security.
    let mutex = unsafe { CreateMutexW(core::ptr::null(), 0, name.as_ptr()) };
    if mutex.is_null() {
        return;
    }
    // The wait gives a watcher of the previous version time to leave.
    // SAFETY: the handle just created; it is held until the process ends.
    let owned = unsafe { WaitForSingleObject(mutex, 10_000) };
    if owned != WAIT_OBJECT_0 && owned != WAIT_ABANDONED {
        return;
    }

    let (Some(discord), shim) = (
        paths::discord_dir(),
        paths::installed_dir().join(shim::SHIM),
    ) else {
        return;
    };
    let installed = stamp(&shim);
    let mut watcher = Watcher::default();
    let mut reported = String::new();
    while installed.is_some() && stamp(&shim) == installed {
        match watcher.look(&discord, &shim) {
            Ok(Changed::Installed) => {
                log::append_launch("event=repair.reinstalled by=watcher");
                reported.clear();
            }
            Ok(_) => {}
            // Retried at every look, logged when it changes.
            Err(error) => {
                let error = error.to_string();
                if error != reported {
                    log::append_launch(&format!("event=watch.error error={error}"));
                    reported = error;
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
