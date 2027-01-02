use super::Cli;
use chm::Result;
use chm::model::{Harness, RegisteredRoot};
use chm::registry::{self, SCHEMA_VERSION};
use clap::{Subcommand, ValueEnum};
use serde_json::json;
use std::path::PathBuf;

#[derive(Subcommand)]
pub(super) enum Root {
    /// Inspect last successful capture and delivery health without reading files.
    Status {
        #[arg(long)]
        project: String,
    },
    Add {
        #[arg(long)]
        harness: Harness,
        #[arg(long)]
        project: String,
        #[arg(long)]
        path: PathBuf,
        /// Also read MEMORY.md and visible top-level topic Markdown in this Claude directory.
        #[arg(long)]
        claude_native: bool,
    },
    List {
        /// Include confirmed empty project names in JSON for sidebar filtering.
        #[arg(long)]
        empty_projects: bool,
    },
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
    pub(super) fn root(&self, command: &Root) -> Result<()> {
        match command {
            Root::Status { project } => {
                self.print_result(
                    "items",
                    chm::collector::root_status(&self.state_dir, project)?,
                )?;
            }
            Root::Add {
                harness,
                project,
                path,
                claude_native,
            } => {
                let mut root = RegisteredRoot::new(*harness, project, path)?;
                if *claude_native {
                    root = root.with_claude_native()?;
                }
                let root = registry::add(&self.state_dir, root)?;
                if self.json {
                    println!(
                        "{}",
                        json!({"schema_version": SCHEMA_VERSION, "root": root})
                    );
                } else {
                    print_root(&root);
                }
            }
            Root::List { empty_projects } => {
                let registry = registry::list(&self.state_dir)?;
                if *empty_projects && self.json {
                    // The registry remains usable if a busy or older library
                    // cannot prove which projects are empty.
                    let empty = chm::store::empty_projects(&self.state_dir, &registry.roots)
                        .unwrap_or_default();
                    println!(
                        "{}",
                        json!({"schema_version": SCHEMA_VERSION,
                        "roots":registry.roots,"empty_projects":empty})
                    );
                } else if self.json {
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
