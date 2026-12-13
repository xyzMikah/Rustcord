#![cfg(windows)]

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use rustcord_launcher::{LaunchOptions, launch};

fn loader_dll() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    for ancestor in exe.ancestors().skip(1) {
        let candidate = ancestor.join(rustcord_shared::paths::LOADER_DLL);
        if candidate.is_file() {
            return candidate;
        }
    }
    panic!(
        "could not find {} above {}",
        rustcord_shared::paths::LOADER_DLL,
        exe.display()
    );
}

#[test]
#[ignore = "starts cmd.exe and injects the loader"]
fn injects_into_a_helper_process() {
    let loader = loader_dll();
    assert!(
        loader.is_file(),
        "build the workspace first: {}",
        loader.display()
    );

    let options = LaunchOptions {
        exe: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
        loader: Some(loader),
        args: vec![
            OsString::from("/c"),
            OsString::from("ping"),
            OsString::from("-n"),
            OsString::from("2"),
            OsString::from("127.0.0.1"),
        ],
        wait: true,
        build: Some("probe".to_owned()),
    };

    let report = launch(&options).expect("injection failed");
    let log = fs::read_to_string(rustcord_shared::paths::loader_log()).expect("loader log");
    let expected = format!("event=loader.attach pid={}", report.pid);
    assert!(log.contains(&expected), "missing {expected} in:\n{log}");
}
