//! Rustcord's installer: one window, as Vencord's, that installs the copy of
//! Rustcord it carries and makes Discord start through it.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;
mod work;

#[cfg(windows)]
fn main() {
    // Rustcord's updater runs the newest installer this way: no window, and
    // Discord stays open; files in use are swapped for its next start.
    if std::env::args().any(|a| a == "--update") {
        std::process::exit(match work::install() {
            Ok(_) => 0,
            Err(e) => {
                rustcord_shared::log::append_launch(&format!("event=update.failed error={e}"));
                1
            }
        });
    }
    gui::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Rustcord installer runs on Windows only.");
    std::process::exit(1);
}
