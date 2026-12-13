//! Rustcord's installer: one window, as Vencord's, that installs the copy of
//! Rustcord it carries and makes Discord start through it.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;
mod work;

#[cfg(windows)]
fn main() {
    gui::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The Rustcord installer runs on Windows only.");
    std::process::exit(1);
}
