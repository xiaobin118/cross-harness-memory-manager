use chm::model::{Harness, RegisteredRoot};
use chm::reconcile::{open_vault, scan};
use chm::registry::{self, SCHEMA_VERSION};
use chm::store::{MemorySummary, Store};
use chm::{Error, Result};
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
    /// Read registered sources and reconcile edits without writing back.
    Scan {
        #[arg(long)]
        project: Option<String>,
    },
    /// List current revisions, optionally limited to a registered project.
    List {
        #[arg(long)]
        project: Option<String>,
    },
    /// Show the current revision and index status without exposing its body.
    Show { memory_id: String },
    /// Search ordinary, indexed revisions in one project.
    Search {
        query: String,
        #[arg(long)]
        project: String,
    },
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

fn print_memory(memory: &MemorySummary) {
    println!(
        "{}\tv{}\t{}\tindexed={}",
        memory.memory_id, memory.version, memory.scope, memory.indexed
    );
}

impl Cli {
    pub fn run(&self) -> Result<()> {
        let Command::Memory(command) = &self.command;
        if let Memory::Root(root) = command {
            return self.root(root);
        }
        std::fs::create_dir_all(&self.state_dir)?;
        let state = dunce::canonicalize(&self.state_dir)?;
        let mut roots = registry::list(&state)?.roots;
        // Opening SQLite may itself create files. Check every root, even when
        // the requested scan is limited to a different project.
        if roots.iter().any(|root| state.starts_with(root.path())) {
            return Err(Error::InvalidInput);
        }
        let vault = open_vault(&state)?;
        let mut store = Store::open(&state.join("memory.sqlite3"), &vault)?;
        let memories = match command {
            Memory::Root(_) => unreachable!("root commands use only the registry"),
            Memory::Scan { project } => {
                if let Some(project) = project {
                    roots.retain(|root| root.project() == project);
                }
                let items = scan(&mut store, &roots)?;
                if self.json {
                    println!(
                        "{}",
                        json!({"schema_version": SCHEMA_VERSION, "items": items})
                    );
                } else {
                    for item in &items {
                        println!(
                            "{}\t{}\tv{}\t{}",
                            item.source_id.as_str(),
                            item.memory_id,
                            item.version,
                            item.action
                        );
                    }
                }
                return Ok(());
            }
            Memory::List { project } => store.memories(project.as_deref())?,
            Memory::Show { memory_id } => {
                let memory = store.summary(memory_id)?;
                if self.json {
                    println!(
                        "{}",
                        json!({"schema_version": SCHEMA_VERSION, "memory": memory})
                    );
                } else {
                    print_memory(&memory);
                }
                return Ok(());
            }
            Memory::Search { query, project } => store.search_summaries(project, query)?,
        };
        if self.json {
            println!(
                "{}",
                json!({"schema_version": SCHEMA_VERSION, "memories": memories})
            );
        } else {
            for memory in &memories {
                print_memory(memory);
            }
        }
        Ok(())
    }

    fn root(&self, command: &Root) -> Result<()> {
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
