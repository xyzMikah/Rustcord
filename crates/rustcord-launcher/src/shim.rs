//! Installing the shim in place of Discord's launcher, and taking it out.

use std::fs;
use std::path::{Path, PathBuf};

use rustcord_shared::paths;

use crate::error::{Error, Result};

/// Bytes only Rustcord's shim contains.
pub const SHIM_MARKER: &str = "rustcord-shim:6f1c2a9e";

/// What Discord looks for in the root launcher to tell how new it is. A
/// launcher without it counts as version 0, and Discord's updater installs its
/// own over it. This is the value of the launcher the shim forwards to.
pub const LAUNCHER_CAPABILITY: &str = "discord-launcher-capability-version=2;";

pub const SHIM: &str = "rustcord_shim.exe";
pub(crate) const LAUNCHER: &str = "Discord.exe";
/// What `rustcord install` copies to the stable folder.
const FILES: [&str; 3] = ["rustcord.exe", paths::LOADER_DLL, SHIM];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    Installed,
    Removed,
    Nothing,
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.to_owned();
    move |source| Error::Io { path, source }
}

/// Whether `path` is Rustcord's shim.
pub fn is_shim(path: &Path) -> Result<bool> {
    let bytes = fs::read(path).map_err(io(path))?;
    let marker = SHIM_MARKER.as_bytes();
    Ok(bytes.windows(marker.len()).any(|w| w == marker))
}

fn discord() -> Result<PathBuf> {
    paths::discord_dir().ok_or_else(|| Error::NoInstall(PathBuf::from("%LOCALAPPDATA%")))
}

/// Renames `path` out of the way, which works even while it is running or
/// loaded, and returns its new name. An earlier one may still be in use, so
/// this takes the first name it can free.
fn set_aside(path: &Path) -> Result<PathBuf> {
    let free = (0..16)
        .map(|n| {
            let mut name = path.as_os_str().to_owned();
            name.push(if n == 0 {
                ".old".to_owned()
            } else {
                format!(".old{n}")
            });
            PathBuf::from(name)
        })
        .find(|old| {
            let _ = fs::remove_file(old);
            !old.exists()
        });
    let old = free.ok_or_else(|| io(path)(std::io::ErrorKind::AlreadyExists.into()))?;
    fs::rename(path, &old).map_err(io(path))?;
    Ok(old)
}

/// Copies `from` over `to`. A running program or loaded DLL cannot be written,
/// but it can be renamed out of the way.
fn replace(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        set_aside(to)?;
    }
    fs::copy(from, to).map_err(io(from))?;
    Ok(())
}

/// Removes the `.old*` copies `replace` leaves behind. A file still loaded in
/// a running process cannot be deleted; that is fine and ignored.
fn remove_leftovers(dir: &Path, name: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        if let Some(tail) = file.strip_prefix(name)
            && tail.starts_with(".old")
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Copies Rustcord from `source` (the running CLI's folder) to the stable
/// folder and puts the shim in place of Discord's launcher.
pub fn install(source: &Path) -> Result<()> {
    let bin = paths::installed_dir();
    fs::create_dir_all(&bin).map_err(io(&bin))?;
    if source != bin {
        if let Some(missing) = FILES.iter().map(|f| source.join(f)).find(|f| !f.is_file()) {
            return Err(Error::LoaderMissing(missing));
        }
        for name in FILES {
            replace(&source.join(name), &bin.join(name))?;
        }
    }
    // Older installs left renamed copies behind; clear them once the new
    // files are in place so the folder holds exactly one build.
    for name in FILES {
        remove_leftovers(&bin, name);
    }
    put_shim(&discord()?, &bin.join(SHIM))
}

/// Puts `shim` at `discord\Discord.exe`, keeping Discord's own launcher.
pub fn put_shim(discord: &Path, shim: &Path) -> Result<()> {
    let launcher = discord.join(LAUNCHER);
    let original = discord.join(paths::ORIGINAL_LAUNCHER);
    let ours = is_shim(&launcher)?;
    if ours && !original.is_file() {
        return Err(Error::NoOriginal(original));
    }

    // Build the new file fully before touching the old one.
    let staged = discord.join("Discord.rustcord-new.exe");
    fs::copy(shim, &staged).map_err(io(shim))?;
    // Shortcuts that take their icon from the program keep Discord's.
    #[cfg(windows)]
    if let Ok(ico) = fs::read(discord.join("app.ico"))
        && let Err(e) = crate::icon::embed(&staged, &ico)
    {
        rustcord_shared::log::append_launch(&format!("event=install.no_icon error={e}"));
    }

    if ours {
        replace(&staged, &launcher)?;
        let _ = fs::remove_file(&staged);
    } else {
        // `rename` replaces an older backup.
        fs::rename(&launcher, &original).map_err(io(&launcher))?;
        if let Err(e) = fs::rename(&staged, &launcher) {
            let _ = fs::rename(&original, &launcher);
            return Err(io(&launcher)(e));
        }
    }
    Ok(())
}

/// Puts Discord's own launcher back.
pub fn remove_shim(discord: &Path) -> Result<Changed> {
    let launcher = discord.join(LAUNCHER);
    let original = discord.join(paths::ORIGINAL_LAUNCHER);
    if launcher.is_file() && !is_shim(&launcher)? {
        // Discord already put its own back.
        let _ = fs::remove_file(&original);
        return Ok(Changed::Nothing);
    }
    if !original.is_file() {
        return Err(Error::NoOriginal(original));
    }
    fs::rename(&original, &launcher).map_err(io(&launcher))?;
    Ok(Changed::Removed)
}

pub fn uninstall() -> Result<Changed> {
    let discord = discord()?;
    // First mark Rustcord as uninstalled, so that the watcher does not repair
    // what is removed next. The watcher runs this file, so it is renamed.
    let shim = paths::installed_dir().join(SHIM);
    let aside = shim.is_file().then(|| set_aside(&shim)).transpose()?;
    let changed = remove_shim(&discord);
    if changed.is_err()
        && let Some(aside) = aside
    {
        let _ = fs::rename(aside, &shim);
    }
    changed
}

/// Reinstalls the shim if Rustcord is installed and Discord replaced it.
pub fn repair() -> Result<Changed> {
    let shim = paths::installed_dir().join(SHIM);
    let discord = discord()?;
    if !shim.is_file() || is_shim(&discord.join(LAUNCHER))? {
        return Ok(Changed::Nothing);
    }
    put_shim(&discord, &shim)?;
    Ok(Changed::Installed)
}
