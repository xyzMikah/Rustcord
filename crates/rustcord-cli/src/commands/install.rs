use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use rustcord_launcher::shim::{self, Changed};

pub fn install(args: &[OsString]) -> ExitCode {
    report("install", args, || {
        let exe = std::env::current_exe().unwrap_or_default();
        shim::install(exe.parent().unwrap_or(Path::new(".")))?;
        #[cfg(windows)]
        rustcord_launcher::autostart::enable()?;
        println!("Discord now starts through Rustcord when opened normally.");
        println!("Quit Discord and open it again. Undo with `rustcord uninstall`.");
        Ok(())
    })
}

pub fn uninstall(args: &[OsString]) -> ExitCode {
    report("uninstall", args, || {
        let changed = shim::uninstall()?;
        #[cfg(windows)]
        rustcord_launcher::autostart::disable();
        match changed {
            Changed::Removed => println!("Discord's own launcher is back."),
            _ => println!("Discord's launcher was already its own."),
        }
        Ok(())
    })
}

pub fn repair(args: &[OsString]) -> ExitCode {
    report("repair", args, || {
        if shim::repair()? == Changed::Installed {
            rustcord_shared::log::append_launch("event=repair.reinstalled");
            println!("Restored Rustcord's launcher.");
        }
        Ok(())
    })
}

fn report(
    name: &str,
    args: &[OsString],
    run: impl FnOnce() -> rustcord_launcher::Result<()>,
) -> ExitCode {
    if !args.is_empty() {
        eprintln!("rustcord {name}: takes no arguments");
        return ExitCode::FAILURE;
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rustcord {name}: {error}");
            rustcord_shared::log::append_launch(&format!("event={name}.error error={error}"));
            ExitCode::FAILURE
        }
    }
}
