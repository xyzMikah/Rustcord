mod cli;
mod commands;

fn main() -> std::process::ExitCode {
    cli::run(std::env::args_os().skip(1))
}
