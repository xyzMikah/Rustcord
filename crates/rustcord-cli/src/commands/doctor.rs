use std::ffi::OsString;
use std::process::ExitCode;

pub fn run(args: &[OsString]) -> ExitCode {
    if args
        .iter()
        .any(|arg| matches!(arg.to_str(), Some("-h" | "--help")))
    {
        println!("rustcord doctor\n\nShows the Phoenix install, loader and recent log lines.");
        return ExitCode::SUCCESS;
    }

    let report = rustcord_launcher::doctor::inspect();

    match &report.install {
        Some(install) => {
            println!("install:       {}", install.version);
            println!(
                "channel:       {}",
                install.channel.as_deref().unwrap_or("unknown")
            );
            println!("exe:           {}", install.exe.display());
            println!("build dir:     {}", install.dir.display());
        }
        None => println!(
            "install:       {}",
            report.install_error.as_deref().unwrap_or("not found")
        ),
    }

    let loader_state = if report.loader_present {
        ""
    } else {
        " (missing)"
    };
    println!("loader:        {}{loader_state}", report.loader.display());
    println!("data:          {}", report.data_dir.display());
    println!("loader log:    {}", report.loader_log.display());
    if report.loader_tail.is_empty() {
        println!("               (no loader lines yet)");
    }
    for line in &report.loader_tail {
        println!("  {line}");
    }
    println!("launch log:    {}", report.launch_log.display());

    ExitCode::SUCCESS
}
