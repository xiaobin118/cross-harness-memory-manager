use chm::Result;
use chm::model::{Harness, RegisteredRoot};
use chm::registry::{self, SCHEMA_VERSION};
use clap::{Parser, Subcommand, ValueEnum};
use serde_json::json;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "chm", version)]
pub struct Cli {
    #[arg(long, global = true, default_value = ".chm")]
    state_dir: PathBuf,
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(subcommand)]
    Memory(Memory),
}

#[derive(Subcommand)]
enum Memory {
    #[command(subcommand)]
    Root(Root),
}

#[derive(Subcommand)]
enum Root {
    Add {
        #[arg(long)]
        harness: Harness,
        #[arg(long)]
        project: String,
        #[arg(long)]
        path: PathBuf,
    },
    List,
}

fn print_root(root: &RegisteredRoot) {
    println!(
        "{}\t{}\t{}\t{}",
        root.id(),
        root.harness().to_possible_value().unwrap().get_name(),
        root.project(),
        root.path().display()
    );
}

impl Cli {
    pub fn run(&self) -> Result<()> {
        let Command::Memory(Memory::Root(command)) = &self.command;
        match command {
            Root::Add {
                harness,
                project,
                path,
            } => {
                let root = registry::add(
                    &self.state_dir,
                    RegisteredRoot::new(*harness, project, path)?,
                )?;
                if self.json {
                    println!(
                        "{}",
                        json!({"schema_version": SCHEMA_VERSION, "root": root})
                    );
                } else {
                    print_root(&root);
                }
            }
            Root::List => {
                let registry = registry::list(&self.state_dir)?;
                if self.json {
                    println!("{}", serde_json::to_string(&registry)?);
                } else {
                    for root in &registry.roots {
                        print_root(root);
                    }
                }
            }
        }
        Ok(())
    }
}
