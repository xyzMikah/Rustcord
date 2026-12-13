//! Where Rustcord keeps its files.

use std::path::PathBuf;

/// File name of the injected library, next to the CLI by default.
pub const LOADER_DLL: &str = "rustcord_loader.dll";

/// `%LOCALAPPDATA%\Rustcord`, or a temp fallback outside Windows.
pub fn data_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) => PathBuf::from(base).join("Rustcord"),
        None => std::env::temp_dir().join("Rustcord"),
    }
}

/// `%LOCALAPPDATA%\Discord`, where Phoenix builds and its data live.
pub fn discord_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Discord"))
}

/// `%LOCALAPPDATA%\Rustcord\bin`, where `rustcord install` puts the CLI, the
/// loader and the launcher shim.
pub fn installed_dir() -> PathBuf {
    data_dir().join("bin")
}

/// Discord's own launcher, kept beside the shim that replaced it.
pub const ORIGINAL_LAUNCHER: &str = "Discord.rustcord-original.exe";

pub fn loader_log() -> PathBuf {
    data_dir().join("loader.log")
}

pub fn launch_log() -> PathBuf {
    data_dir().join("launch.log")
}
