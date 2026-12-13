//! Options and report for starting Phoenix with the loader.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct LaunchOptions {
    pub exe: PathBuf,
    /// Defaults to `RUSTCORD_LOADER`, else `rustcord_loader.dll` beside the CLI.
    pub loader: Option<PathBuf>,
    pub args: Vec<OsString>,
    pub wait: bool,
    pub build: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LaunchReport {
    pub pid: u32,
    pub exe: PathBuf,
    pub loader: PathBuf,
    pub launch_log: PathBuf,
    pub waited: bool,
}

pub fn default_loader_path() -> Result<PathBuf> {
    if let Some(overridden) = std::env::var_os("RUSTCORD_LOADER") {
        return Ok(PathBuf::from(overridden));
    }
    let exe = std::env::current_exe().map_err(|source| Error::Io {
        path: PathBuf::from("current executable"),
        source,
    })?;
    let dir = exe.parent().ok_or_else(|| Error::NoParent(exe.clone()))?;
    Ok(dir.join(rustcord_shared::paths::LOADER_DLL))
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::launch;

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
pub use unsupported::launch;
