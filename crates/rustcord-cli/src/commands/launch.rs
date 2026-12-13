use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use rustcord_launcher::{LaunchOptions, find_install};

struct Parsed {
    wait: bool,
    rescan: bool,
    loader: Option<PathBuf>,
    passthrough: Vec<OsString>,
    help: bool,
}

pub fn run(args: &[OsString]) -> ExitCode {
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("rustcord launch: {message}");
            return ExitCode::FAILURE;
        }
    };
    if parsed.help {
        print_help();
        return ExitCode::SUCCESS;
    }

    let install = match find_install() {
        Ok(install) => install,
        Err(error) => {
            eprintln!("rustcord: {error}");
            return ExitCode::FAILURE;
        }
    };

    // Anchors are resolved here, outside Phoenix; the loader only reads them.
    // A failed scan still launches: the loader then patches nothing.
    match rustcord_launcher::anchors::ensure(&install, parsed.rescan) {
        Ok(ensured) => {
            let how = if ensured.scanned { "scanned" } else { "cached" };
            let misses = ensured.anchors.misses.len();
            println!(
                "anchors: {how}, {misses} missing ({})",
                ensured.path.display()
            );
            for (name, why) in &ensured.anchors.misses {
                println!("  missing {name}: {why}");
            }
            rustcord_shared::log::append_launch(&format!(
                "event=anchors.{how} build={} misses={misses}",
                install.version
            ));
        }
        Err(error) => {
            eprintln!("rustcord: anchors unavailable, launching without patches: {error}");
            rustcord_shared::log::append_launch(&format!("event=anchors.error error={error}"));
        }
    }

    let options = LaunchOptions {
        exe: install.exe.clone(),
        loader: parsed.loader,
        args: parsed.passthrough,
        wait: parsed.wait,
        build: Some(install.version.to_string()),
    };

    match rustcord_launcher::launch(&options) {
        Ok(report) => {
            println!(
                "launched Phoenix pid={} build={}",
                report.pid, install.version
            );
            println!("loader: {}", report.loader.display());
            println!("log:    {}", report.launch_log.display());
            if report.waited {
                println!("Phoenix exited");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("rustcord: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: &[OsString]) -> Result<Parsed, String> {
    let mut parsed = Parsed {
        wait: false,
        rescan: false,
        loader: None,
        passthrough: Vec::new(),
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        match arg.to_str() {
            Some("--wait") => parsed.wait = true,
            Some("--rescan") => parsed.rescan = true,
            Some("--loader") => {
                index += 1;
                let value = args.get(index).ok_or("--loader needs a path")?;
                parsed.loader = Some(PathBuf::from(value));
            }
            Some("-h" | "--help") => parsed.help = true,
            Some("--") => {
                parsed.passthrough.extend_from_slice(&args[index + 1..]);
                break;
            }
            Some(other) if other.starts_with('-') => {
                return Err(format!("unknown option: {other}"));
            }
            _ => parsed.passthrough.push(arg.clone()),
        }
        index += 1;
    }
    Ok(parsed)
}

fn print_help() {
    println!(
        "\
rustcord launch [--wait] [--rescan] [--loader <path>] [-- <args...>]

Starts the newest Phoenix build with the Rustcord loader. Close Phoenix first;
a second instance hands off to the running one and the injected copy exits.

Anchors are scanned once per Phoenix build and cached under
%LOCALAPPDATA%\\Rustcord\\anchors. --rescan ignores the cache.
"
    );
}
