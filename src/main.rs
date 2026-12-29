mod cli;
mod pipe_key;

use clap::Parser;
use std::process::ExitCode;

fn json_error(code: &str) {
    eprintln!(
        "{}",
        serde_json::json!({"schema_version": chm::registry::SCHEMA_VERSION,"error":code})
    );
}

fn main() -> ExitCode {
    let command = match cli::Cli::try_parse() {
        Ok(command) => command,
        Err(e) if e.use_stderr() && std::env::args_os().any(|arg| arg == "--json") => {
            json_error("invalid-arguments");
            return ExitCode::from(2);
        }
        Err(e) => e.exit(),
    };
    match command.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if command.json {
                json_error(error.code());
            } else {
                eprintln!("{}: {error}", error.code());
            }
            ExitCode::FAILURE
        }
    }
}
