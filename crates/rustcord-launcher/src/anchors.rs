//! The per-build anchor cache: reuse it while it matches `Discord.exe`, scan
//! and rewrite it otherwise.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rustcord_shared::anchors::{self, Anchors};

use crate::error::{Error, Result};
use crate::install::PhoenixInstall;

#[derive(Debug)]
pub struct Ensured {
    pub anchors: Anchors,
    pub path: PathBuf,
    /// True when this call scanned; false when the cache was reused.
    pub scanned: bool,
}

/// `(size, modified seconds)` of `exe`, the cache's validity key.
pub fn exe_stamp(exe: &Path) -> Result<(u64, u64)> {
    let meta = std::fs::metadata(exe).map_err(|source| Error::Io {
        path: exe.to_owned(),
        source,
    })?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Ok((meta.len(), modified))
}

/// The cached anchors for `install`, scanning when the cache is missing,
/// outdated or for a different file. `force` always rescans.
pub fn ensure(install: &PhoenixInstall, force: bool) -> Result<Ensured> {
    let build = install.version.to_string();
    let path = anchors::cache_path(&build);
    let (size, modified) = exe_stamp(&install.exe)?;

    if !force
        && let Some(cached) = anchors::read(&path)
        && cached.matches(&build, size, modified)
    {
        return Ok(Ensured {
            anchors: cached,
            path,
            scanned: false,
        });
    }

    let ix = rustcord_sigs::Index::open(&install.exe).map_err(|e| Error::Scan(e.to_string()))?;
    let found = rustcord_sigs::resolve(&ix, &build, size, modified);
    anchors::write(&path, &found).map_err(|source| Error::Io {
        path: path.clone(),
        source,
    })?;
    Ok(Ensured {
        anchors: found,
        path,
        scanned: true,
    })
}
