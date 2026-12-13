//! Snapshot of the install, loader and logs, for `rustcord doctor`.

use std::fs;
use std::path::{Path, PathBuf};

use rustcord_shared::paths;

use crate::install::{PhoenixInstall, find_install};

#[derive(Debug)]
pub struct DoctorReport {
    pub install: Option<PhoenixInstall>,
    pub install_error: Option<String>,
    pub loader: PathBuf,
    pub loader_present: bool,
    pub data_dir: PathBuf,
    pub loader_log: PathBuf,
    pub launch_log: PathBuf,
    pub loader_tail: Vec<String>,
}

pub fn inspect() -> DoctorReport {
    let (install, install_error) = match find_install() {
        Ok(install) => (Some(install), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let loader = crate::inject::default_loader_path().unwrap_or_default();
    let loader_log = paths::loader_log();
    let launch_log = paths::launch_log();

    DoctorReport {
        install,
        install_error,
        loader_present: loader.is_file(),
        loader,
        data_dir: paths::data_dir(),
        loader_tail: tail(&loader_log, 5),
        loader_log,
        launch_log,
    }
}

fn tail(path: &Path, count: usize) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}
