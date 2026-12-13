//! Collects the attach facts and writes one line to the loader log.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use rustcord_shared::{log, paths, version::PhoenixVersion};

pub fn record(module_base: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = log::append(&paths::loader_log(), &line(module_base));
    }));
}

/// The Phoenix build this process runs, from its `phoenix-<version>` folder.
pub fn build() -> Option<(std::path::PathBuf, String)> {
    let exe = std::env::current_exe().ok()?;
    let build = exe
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| PhoenixVersion::parse_dir_name(&name.to_string_lossy()))?
        .to_string();
    Some((exe, build))
}

fn line(module_base: usize) -> String {
    let exe = std::env::current_exe().ok();
    let build = exe
        .as_deref()
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|name| PhoenixVersion::parse_dir_name(&name.to_string_lossy()))
        .map(|version| version.to_string())
        .unwrap_or_else(|| "unknown".to_owned());
    let exe = exe
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "unknown".to_owned());

    format!(
        "event=loader.attach pid={} base=0x{module_base:x} build={build} exe={exe}",
        std::process::id()
    )
}
