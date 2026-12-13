//! Finding a Phoenix install and starting it with the Rustcord loader.

pub mod anchors;
#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod command;
pub mod doctor;
pub mod error;
pub mod fallback;
#[cfg(windows)]
mod icon;
pub mod install;
pub mod packaging;
pub mod shim;
pub mod watch;

mod inject;

pub use error::{Error, Result};
pub use inject::{LaunchOptions, LaunchReport, default_loader_path, launch};
pub use install::{PhoenixInstall, find_in, find_install};
pub use shim::{LAUNCHER_CAPABILITY, SHIM_MARKER};
