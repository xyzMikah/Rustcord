//! Locating the newest complete Phoenix build under `%LOCALAPPDATA%\Discord`.

use std::fs;
use std::path::{Path, PathBuf};

use rustcord_shared::paths;
use rustcord_shared::version::PhoenixVersion;

use crate::error::{Error, Result};
use crate::packaging::Packaging;

#[derive(Debug, Clone)]
pub struct PhoenixInstall {
    /// The `Discord` directory that holds every build.
    pub root: PathBuf,
    /// The `phoenix-<version>` directory.
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub version: PhoenixVersion,
    pub channel: Option<String>,
}

pub fn find_install() -> Result<PhoenixInstall> {
    let discord =
        paths::discord_dir().ok_or_else(|| Error::NoInstall(PathBuf::from("%LOCALAPPDATA%")))?;
    find_in(&discord)
}

/// Scans `discord` for `phoenix-*` builds and returns the newest usable one.
///
/// A build is usable when `discord-packaging.json` parses and its
/// `runtime_executable` exists. Invalid or half-extracted builds are skipped.
pub fn find_in(discord: &Path) -> Result<PhoenixInstall> {
    let entries = fs::read_dir(discord).map_err(|source| Error::Io {
        path: discord.to_owned(),
        source,
    })?;

    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| Error::Io {
            path: discord.to_owned(),
            source,
        })?;
        let name = entry.file_name();
        let Some(version) = PhoenixVersion::parse_dir_name(&name.to_string_lossy()) else {
            continue;
        };
        let dir = entry.path();
        let packaging_path = dir.join("discord-packaging.json");
        if !packaging_path.is_file() {
            continue;
        }
        let Ok(packaging) = Packaging::read(&packaging_path) else {
            continue;
        };
        let exe = dir.join(&packaging.runtime_executable);
        if !exe.is_file() {
            continue;
        }
        found.push(PhoenixInstall {
            root: discord.to_owned(),
            dir,
            exe,
            version,
            channel: packaging.channel,
        });
    }

    found.sort_by_key(|build| build.version);
    found
        .pop()
        .ok_or_else(|| Error::NoInstall(discord.to_owned()))
}
