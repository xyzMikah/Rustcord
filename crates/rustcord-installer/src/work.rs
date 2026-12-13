//! What the installer's buttons do. The installer carries its own copy of
//! Rustcord and downloads nothing; Rustcord fetches add-ons itself.

use std::path::{Path, PathBuf};

use rustcord_launcher::shim::{self, Changed};
use rustcord_shared::paths;

/// The Rustcord build this installer carries, embedded by `build.rs`.
mod payload {
    include!(concat!(env!("OUT_DIR"), "/payload.rs"));
}
/// The files a Rustcord install needs: the CLI, the loader and the shim.
const FILES: [&str; 3] = ["rustcord.exe", paths::LOADER_DLL, "rustcord_shim.exe"];
/// Rustcord's default theme.
const THEME: (&str, &str) = (
    "rustcord-red.toml",
    include_str!("../../../assets/themes/rustcord-red.toml"),
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    NoDiscord,
    NotInstalled,
    /// Rustcord's files are in place. Discord's updater sometimes puts its
    /// own launcher back for a moment; Rustcord's watcher, or Repair, swaps
    /// it out again, so that still counts as installed.
    Installed,
}

/// Whether Discord is here, and whether Rustcord is installed on it.
pub fn status() -> Status {
    let Some(discord) = paths::discord_dir().filter(|d| d.is_dir()) else {
        return Status::NoDiscord;
    };
    let ours = shim::is_shim(&discord.join("Discord.exe")).unwrap_or(false);
    let files = paths::installed_dir().join(shim::SHIM).is_file();
    if ours || files {
        Status::Installed
    } else {
        Status::NotInstalled
    }
}

/// The Discord folder, for the window to show.
pub fn discord_dir() -> Option<PathBuf> {
    paths::discord_dir().filter(|d| d.is_dir())
}

/// Closes Discord, does `work`, then opens Discord again if it was open.
pub fn with_discord_closed(
    work: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let was_open = close_discord()?;
    let result = work();
    if was_open {
        clear_fallback();
    }
    if was_open
        && result.is_ok()
        && let Some(discord) = discord_dir()
    {
        let _ = std::process::Command::new(discord.join("Discord.exe")).spawn();
    }
    result
}

/// Installs the Rustcord this installer carries: Install and Reinstall.
pub fn install() -> Result<String, String> {
    if status() == Status::NoDiscord {
        return Err("Discord isn't installed. Install Discord first, then run this again.".into());
    }
    let dir = std::env::temp_dir().join(format!("rustcord-install-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not make a temporary folder: {e}"))?;
    let result = (|| {
        // The installer's own copy; a build beside it, as in `target\release`,
        // when it was built without one.
        let source = if payload::FILES.is_empty() {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_path_buf))
                .filter(|d| FILES.iter().all(|f| d.join(f).is_file()))
                .ok_or("This installer doesn't contain Rustcord. Download it again from Rustcord's website.")?
        } else {
            for (name, bytes) in payload::FILES {
                std::fs::write(dir.join(name), bytes)
                    .map_err(|e| format!("Couldn't unpack {name}: {e}"))?;
            }
            dir.clone()
        };
        put_theme();
        shim::install(&source).map_err(|e| e.to_string())?;
        rustcord_launcher::autostart::enable().map_err(|e| e.to_string())?;
        Ok("Rustcord is installed.".to_string())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Puts Rustcord's launcher back if a Discord update replaced it, without
/// downloading anything.
pub fn repair() -> Result<String, String> {
    match shim::repair().map_err(|e| e.to_string())? {
        Changed::Installed => Ok("Repaired: Discord starts through Rustcord again.".into()),
        _ => Ok("Nothing needed repairing. Use Reinstall to download Rustcord again.".into()),
    }
}

/// Puts Discord's own launcher back, stops Rustcord's watcher and removes
/// Rustcord's program files; settings and themes stay.
pub fn uninstall() -> Result<String, String> {
    rustcord_launcher::autostart::disable();
    stop("rustcord_shim.exe");
    let changed = shim::uninstall().map_err(|e| e.to_string())?;
    stop("rustcord_shim.exe");
    let bin = paths::installed_dir();
    if let Ok(entries) = std::fs::read_dir(&bin) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let _ = std::fs::remove_dir(&bin);
    Ok(match changed {
        Changed::Removed => "Rustcord is uninstalled. Discord opens as normal again.".into(),
        _ => "Rustcord wasn't installed.".into(),
    })
}

/// Closes every Discord process and waits for them to go; whether any was
/// open.
#[cfg(windows)]
fn close_discord() -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let running = || {
        std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq Discord.exe", "/NH"])
            .creation_flags(NO_WINDOW)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("Discord.exe"))
            .unwrap_or(false)
    };
    if !running() {
        return Ok(false);
    }
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/IM", "Discord.exe"])
        .creation_flags(NO_WINDOW)
        .output();
    for _ in 0..50 {
        if !running() {
            // A moment more for Windows to let go of its files.
            std::thread::sleep(std::time::Duration::from_millis(500));
            return Ok(true);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("Couldn't close Discord. Quit it from the tray, then try again.".into())
}

#[cfg(not(windows))]
fn close_discord() -> Result<bool, String> {
    Ok(false)
}

/// Ends every process named `image`.
#[cfg(windows)]
fn stop(image: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/IM", image])
        .creation_flags(0x0800_0000)
        .output();
    std::thread::sleep(std::time::Duration::from_millis(300));
}

#[cfg(not(windows))]
fn stop(_image: &str) {}

/// Closing Discord mid-start looks to its launcher like Phoenix failing to
/// boot, which can hand Discord over to the old Electron app; undone here.
fn clear_fallback() {
    if let Some(discord) = discord_dir() {
        rustcord_launcher::fallback::keep_phoenix(&discord);
    }
}

/// Rustcord's default theme, unless the themes folder already has it.
fn put_theme() {
    let dir = paths::data_dir().join("themes");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(THEME.0);
    if !file.exists() {
        let _ = std::fs::write(file, THEME.1);
    }
}

/// Downloads `url` to `to`; the error is Windows' code, or -1 for nothing.
#[cfg(windows)]
pub fn fetch(url: &str, to: &Path) -> Result<(), i32> {
    #[link(name = "urlmon")]
    unsafe extern "system" {
        fn URLDownloadToFileW(
            caller: *mut core::ffi::c_void,
            url: *const u16,
            file: *const u16,
            reserved: u32,
            callback: *mut core::ffi::c_void,
        ) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let file = wide(&to.to_string_lossy());
    // SAFETY: two NUL-terminated strings; no caller or callback.
    let hr = unsafe {
        URLDownloadToFileW(
            core::ptr::null_mut(),
            wide(url).as_ptr(),
            file.as_ptr(),
            0,
            core::ptr::null_mut(),
        )
    };
    let size = std::fs::metadata(to).map(|m| m.len()).unwrap_or(0);
    match (hr, size) {
        (0, 0) => Err(-1),
        (0, _) => Ok(()),
        _ => Err(hr),
    }
}
