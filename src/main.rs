mod analysis;
mod cli;
mod context_output;
mod pipe_key;
#[cfg(windows)]
mod wsl;
#[cfg(windows)]
mod wsl_path;

use clap::Parser;
use std::process::ExitCode;

fn json_error(code: &str) {
    eprintln!(
        "{}",
        serde_json::json!({"schema_version": chm::registry::SCHEMA_VERSION,"error":code})
    );
}

fn requested_json() -> bool {
    let mut args = std::env::args_os().skip(1).peekable();
    let mut wrapper = cfg!(windows) && args.peek().is_some_and(|value| value == "wsl");
    while let Some(arg) = args.next() {
        if arg == "--" {
            if wrapper {
                wrapper = false;
                continue;
            }
            break;
        }
        if arg == "--json"
            || arg == "--format=json"
            || (arg == "--format" && args.peek().is_some_and(|v| v == "json"))
        {
            return true;
        }
    }
    false
}

fn main() -> ExitCode {
    let command = match cli::Cli::try_parse() {
        Ok(command) => command,
        Err(e) if e.use_stderr() && requested_json() => {
            json_error("invalid-arguments");
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    #[cfg(windows)]
    if let Some(status) = command.run_wsl() {
        return status;
    }
    match command.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if command.json_errors() {
                json_error(error.code());
            } else {
                eprintln!("{}: {error}", error.code());
            }
            ExitCode::FAILURE
        }
    }
}
