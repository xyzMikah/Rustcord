//! Starting the watcher now and at every logon, through the user's `Run` key.

use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use rustcord_shared::paths;

use crate::error::{Error, Result};
use crate::shim::SHIM;
use crate::watch::WATCH_ARG;

const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "Rustcord";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn reg(args: &[&str]) -> std::io::Result<bool> {
    Command::new("reg")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|status| status.success())
}

fn failed(path: &Path) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.to_owned();
    move |source| Error::Io { path, source }
}

/// Registers the installed watcher for logon and starts it.
pub fn enable() -> Result<()> {
    let shim = paths::installed_dir().join(SHIM);
    let command = format!("\"{}\" {WATCH_ARG}", shim.display());
    let added = reg(&["add", KEY, "/v", VALUE, "/d", &command, "/f"]).map_err(failed(&shim))?;
    if !added {
        return Err(failed(&shim)(std::io::Error::other(
            "could not add the logon entry",
        )));
    }
    Command::new(&shim)
        .arg(WATCH_ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed(&shim))?;
    Ok(())
}

/// Removes the logon entry. A running watcher leaves by itself on uninstall.
pub fn disable() {
    let _ = reg(&["delete", KEY, "/v", VALUE, "/f"]);
}
