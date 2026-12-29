mod cli;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let command = cli::Cli::parse();
    match command.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if command.json {
                eprintln!(
                    "{}",
                    serde_json::json!({
                        "schema_version": chm::registry::SCHEMA_VERSION, "error": error.code()
                    })
                );
            } else {
                eprintln!("{}: {error}", error.code());
            }
            ExitCode::FAILURE
        }
    }
}
