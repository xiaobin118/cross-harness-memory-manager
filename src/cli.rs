use chm::model::{Harness, RegisteredRoot};
use chm::reconcile::{open_vault, scan};
use chm::registry::{self, SCHEMA_VERSION};
use chm::review::Choice;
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
    /// Inspect divergent sources and record a review decision.
    #[command(subcommand)]
    Conflicts(Conflicts),
    /// Preview a merge. Apply the returned plan ID to commit it.
    Merge {
        #[arg(value_name = "SOURCE_ID", required = true)]
        sources: Vec<String>,
        /// Append to an existing memory instead of creating a new entry.
        #[arg(long, value_name = "TARGET_ID")]
        into: Option<String>,
    },
    /// Bind a manager-owned file or preview a write to an existing binding.
    #[command(subcommand)]
    Projection(Projection),
    /// Commit a previously previewed merge or projection.
    Apply { plan_id: String },
    /// Preview a reverse projection. Apply the returned plan to restore it.
    Undo { operation_id: String },
}

#[derive(Subcommand)]
enum Projection {
    /// Explicitly associate a memory with a manager-owned target.
    Bind {
        memory_id: String,
        #[arg(long, value_name = "ROOT_ID")]
        root: String,
        #[arg(long)]
        path: String,
    },
    /// Preview the current memory version for this binding.
    Plan { binding_id: String },
}

#[derive(Subcommand)]
enum Conflicts {
    List,
    Show {
        id: String,
    },
    Resolve {
        id: String,
        /// For text, pipe UTF-8 Markdown into standard input.
        #[arg(long, value_enum)]
        take: Take,
        /// Review token from conflicts show.
        #[arg(long, value_name = "TOKEN")]
        expected: String,
        /// Select a particular source when several are available.
        #[arg(long, value_name = "SOURCE_ID")]
        source: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Take {
    Central,
    Source,
    Text,
}

impl Take {
    fn choice(self, source: Option<&str>) -> Result<Choice> {
        match (self, source) {
            (Self::Source, id) => Ok(Choice::Source(id.map(str::to_owned))),
            (Self::Central, None) => Ok(Choice::Central),
            (Self::Text, None) => {
                let text = std::io::read_to_string(std::io::stdin().lock())
                    .map_err(|_| Error::InvalidInput)?;
                if text.trim().is_empty() {
                    return Err(Error::InvalidInput);
                }
                Ok(Choice::Text(text))
            }
            _ => Err(Error::InvalidInput),
        }
    }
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

fn registered_root<'a>(roots: &'a [RegisteredRoot], id: &str) -> Result<&'a RegisteredRoot> {
    let target = roots
        .iter()
        .find(|root| root.id() == id)
        .ok_or(Error::RootUnavailable)?;
    if roots
        .iter()
        .any(|root| root.id() != id && root.path() == target.path())
    {
        return Err(Error::ScopeMismatch);
    }
    Ok(target)
}

impl Cli {
    pub fn run(&self) -> Result<()> {
        let Command::Memory(command) = &self.command;
        if let Memory::Root(root) = command {
            return self.root(root);
        }
        std::fs::create_dir_all(&self.state_dir)?;
        let state = dunce::canonicalize(&self.state_dir)?;
        let _registry_guard = matches!(
            command,
            Memory::Projection(_) | Memory::Apply { .. } | Memory::Undo { .. }
        )
        .then(|| registry::read_lock(&state))
        .transpose()?;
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
            Memory::Conflicts(command) => match command {
                Conflicts::List => return self.print_result("conflicts", store.conflicts()?),
                Conflicts::Show { id } => {
                    return self.print_result("conflict", store.conflict(id)?);
                }
                Conflicts::Resolve {
                    id,
                    take,
                    expected,
                    source,
                } => {
                    let choice = take.choice(source.as_deref())?;
                    return self.print_result("receipt", store.resolve(id, expected, choice)?);
                }
            },
            Memory::Merge { sources, into } => {
                return self.print_result("plan", store.plan_merge(sources, into.as_deref())?);
            }
            Memory::Projection(Projection::Bind {
                memory_id,
                root,
                path,
            }) => {
                let binding = store.bind(memory_id, registered_root(&roots, root)?, path)?;
                return self.print_result("binding", json!({"binding_id":binding}));
            }
            Memory::Projection(Projection::Plan { binding_id }) => {
                let target = store.projection_target(binding_id)?.ok_or(Error::Missing)?;
                let root = registered_root(&roots, &target.root_id)?;
                return self.print_result("plan", store.plan(binding_id, target.version, root)?);
            }
            Memory::Apply { plan_id } => {
                if let Some(target) = store.projection_target(plan_id)? {
                    let root = registered_root(&roots, &target.root_id)?;
                    return self.print_result("receipt", store.apply(plan_id, root)?);
                }
                return self.print_result("receipt", store.apply_merge(plan_id)?);
            }
            Memory::Undo { operation_id } => {
                let target = store
                    .projection_target(operation_id)?
                    .ok_or(Error::Missing)?;
                let root = registered_root(&roots, &target.root_id)?;
                return self.print_result("plan", store.undo(operation_id, root)?);
            }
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

    // Both output modes use the same redacted service views. In particular
    // previewing a merge must not expose bodies or vault references via Debug.
    fn print_result(&self, key: &str, view: impl serde::Serialize) -> Result<()> {
        if self.json {
            println!("{}", json!({"schema_version": SCHEMA_VERSION, (key): view}));
        } else {
            println!("{}", serde_json::to_string_pretty(&view)?);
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
