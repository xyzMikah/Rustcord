//! Append-only line logs.
//!
//! Logging never returns an error to the caller: a missing log must not break
//! injection or startup. Each line is prefixed with a UTC timestamp.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::time;

pub fn append(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{} {}", time::now_rfc3339(), line)
}

pub fn append_loader(line: &str) {
    let _ = append(&crate::paths::loader_log(), line);
}

pub fn append_launch(line: &str) {
    let _ = append(&crate::paths::launch_log(), line);
}
