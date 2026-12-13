use std::ffi::OsString;
use std::process::ExitCode;

use crate::commands;

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let args: Vec<OsString> = args.collect();
    match args.first().and_then(|arg| arg.to_str()) {
        Some("launch") => commands::launch::run(&args[1..]),
        Some("doctor") => commands::doctor::run(&args[1..]),
        Some("install") => commands::install::install(&args[1..]),
        Some("uninstall") => commands::install::uninstall(&args[1..]),
        Some("repair") => commands::install::repair(&args[1..]),
        Some("sigs") => commands::sigs::run(&args[1..]),
        Some("-h" | "--help" | "help") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some("-V" | "--version" | "version") => {
            println!("rustcord {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("unknown command: {other}");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "\
rustcord {version}

USAGE:
    rustcord <command> [options]

COMMANDS:
    install   Make Discord start through Rustcord when opened normally
    uninstall Put Discord's own launcher back
    repair    Reinstall if Discord replaced Rustcord's launcher
    launch    Start Phoenix with the Rustcord loader
    doctor    Show the install, loader and recent log lines
    sigs      Inspect a Phoenix binary (see `rustcord sigs --help`)

OPTIONS:
    launch --wait             Wait for Phoenix to exit
    launch --loader <path>    Use a specific loader DLL
    launch -- <args...>       Pass arguments to Phoenix
    -h, --help                Show this help
    -V, --version             Show the version

ENVIRONMENT:
    RUSTCORD_LOADER           Override the loader DLL path
",
        version = env!("CARGO_PKG_VERSION")
    );
}
