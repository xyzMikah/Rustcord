//! Discord may put its own launcher back. The watcher restores Rustcord's; it
//! is started at logon, and again here in case it was stopped since.

use std::os::windows::process::CommandExt;
use std::process::Command;

use rustcord_shared::paths;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn schedule() {
    let shim = paths::installed_dir().join("rustcord_shim.exe");
    if !shim.is_file() {
        return;
    }
    // The thread starts once the loader lock is released.
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = Command::new(shim)
            .arg("--rustcord-watch")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    });
}
