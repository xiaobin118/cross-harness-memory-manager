use crate::context_output::{self, Format};
use crate::pipe_key::open_vault;
use chm::collector::Collector;
use chm::discovery::Locations;
use chm::model::{Harness, RegisteredRoot};
use chm::registry::{self, SCHEMA_VERSION};
use chm::review::Choice;
use chm::store::{
    LoadEvidence, MemorySummary, SessionReport, SignedOutcome, Store, read_agent_cursor,
};
use chm::watch::Watcher;
use chm::{Error, Result};
use clap::{Parser, Subcommand, ValueEnum};
use serde_json::json;
use std::{
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Parser)]
#[command(name = "chm", version)]
pub struct Cli {
    #[arg(long, global = true, default_value = ".chm")]
    state_dir: PathBuf,
    #[arg(long, global = true)]
    pub json: bool,
    /// Refuse to initialize a state directory that has gone away since selection.
    #[arg(long, global = true)]
    require_existing_state: bool,
    /// Supply exactly 32 random key bytes via stdin, then close the pipe.
    /// The first vault command associates this state directory with the key.
    /// Root, audit, diagnose and context ignore this option. Incompatible with --take text.
    #[arg(long, global = true)]
    key_stdin: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run Linux CHM in one named WSL distribution. Put Linux arguments after --.
    #[cfg(windows)]
    Wsl(crate::wsl::Wsl),
    #[command(subcommand)]
    Memory(Memory),
}

#[derive(Subcommand)]
enum Memory {
    /// Enumerate WSL distributions available to this Windows user.
    #[cfg(windows)]
    WslList,
    /// Explicitly provision a fresh Windows credential for an unconfigured library.
    #[cfg(windows)]
    InitSystemKey,
    /// Recall approved project memories for a task. Read-only, always JSON.
    Recall {
        /// Working directory resolved against the trusted state/recall.json.
        #[arg(long, default_value = ".")]
        cwd: PathBuf,
        #[arg(
            long,
            required_unless_present_any = ["query_stdin","expand_codex"],
            conflicts_with = "query_stdin",
            allow_hyphen_values = true
        )]
        query: Option<String>,
        /// Read up to 16 KiB of UTF-8 task text without exposing it in argv.
        #[arg(long, conflicts_with = "key_stdin")]
        query_stdin: bool,
        /// Opt into task-specific, versioned hints for the Codex experiment.
        #[arg(long)]
        layered_codex: bool,
        /// Recheck one Codex ticket against the current trusted workspace.
        #[arg(long, conflicts_with_all = ["query", "query_stdin", "layered_codex"])]
        expand_codex: Option<String>,
        #[arg(long, default_value_t = 5)]
        max_items: usize,
        #[arg(long, default_value_t = 16384)]
        max_bytes: usize,
    },
    /// Find local memory directories without importing bodies or changing state.
    Discover {
        #[command(flatten)]
        locations: Locations,
        /// Include relative filenames. The default inventory only counts them.
        #[arg(long)]
        files: bool,
    },
    #[command(subcommand)]
    Root(Root),
    /// Read registered sources and reconcile edits without writing back.
    Scan {
        #[arg(long)]
        project: Option<String>,
    },
    /// Collect edits in the foreground, with a periodic full scan.
    Watch {
        /// Maximum time between full scans, in milliseconds.
        #[arg(long, default_value_t = 30000, value_parser = clap::value_parser!(u32).range(1..))]
        interval_ms: u32,
        /// Complete just the initial capture and delivery attempt.
        #[arg(long)]
        once: bool,
    },
    /// Resume interrupted writes, replay queued observations and rescan.
    Recover,
    /// List redacted events in commit order, including review and write links.
    Audit,
    /// Manage approved project memories or authorize an evidence signer.
    #[command(subcommand)]
    Agent(AgentCommand),
    /// Record, inspect or forget local session evidence.
    #[command(subcommand)]
    Evidence(Evidence),
    /// Report project-scoped conflicts, export blockers and byte-identical entries.
    Diagnose {
        #[arg(long)]
        project: String,
    },
    /// Separate confirmed file publication from externally reported use.
    LoadStatus {
        #[arg(long)]
        project: String,
        /// Include base filenames for ordinary, unblocked bindings in the local library.
        #[arg(long, conflicts_with_all = ["authenticated_only", "evidence_stdin"])]
        file_names: bool,
        /// Read one bounded JSON report from stdin. Never store it.
        #[arg(long, conflicts_with = "key_stdin")]
        evidence_stdin: bool,
        /// Count only signed observations from active root grants.
        #[arg(long, conflicts_with = "evidence_stdin")]
        authenticated_only: bool,
    },
    /// Export explicitly selected ordinary revisions from the last scan.
    Context {
        #[arg(long)]
        project: String,
        #[arg(long, required = true, value_delimiter = ',')]
        ids: Vec<String>,
        /// One positive version per ID. Reject the entire selection on drift.
        #[arg(long, value_delimiter = ',')]
        expect_version: Vec<u64>,
        /// Also check one SOURCE_ID@POSITION per ID from load-status.
        #[arg(long, value_delimiter = ',', requires = "expect_version", value_parser = binding_pin)]
        expect_binding: Vec<(String, u64)>,
        /// Reject unscanned, dirty, gapped or undelivered roots.
        #[arg(long)]
        require_clean: bool,
        #[arg(long, value_enum)]
        format: Option<Format>,
        #[arg(long, default_value_t = 5)]
        max_items: usize,
        #[arg(long, default_value_t = 16384)]
        max_bytes: usize,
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
    Apply {
        plan_id: String,
        /// Recheck the projection preview's source policy before publishing.
        #[arg(long)]
        require_exportable: bool,
    },
    /// Preview a reverse projection. Apply the returned plan to restore it.
    Undo { operation_id: String },
}

#[derive(Subcommand)]
enum AgentCommand {
    /// Review this project's layered recall cards in an existing library.
    Cards {
        #[arg(long, conflicts_with = "key_stdin")]
        project: String,
        /// Include the approved hint for one selected revision.
        #[arg(long, value_name = "ID@VERSION", conflicts_with_all = ["edit_stdin", "apply", "key_stdin"])]
        show: Option<String>,
        /// Preview one JSON edit from stdin (1 to 4096 bytes).
        #[arg(long)]
        edit_stdin: bool,
        /// Commit the same edit with the token from its preview.
        #[arg(long, requires = "edit_stdin", value_name = "TOKEN")]
        apply: Option<String>,
    },
    /// Edit just this project's recall policy, gated by the last curate result.
    Policy {
        #[arg(long)]
        project: String,
        #[arg(long)]
        expected: String,
        /// off, rank, 1..30 days, pin:ID@VERSION or unpin:ID@VERSION.
        #[arg(long)]
        edit: String,
    },
    /// Run the embedded local reviewer for explicit, versioned selections.
    Analyze {
        #[arg(long)]
        project: String,
        #[arg(long, required = true, value_name = "ID@VERSION")]
        item: Vec<String>,
        #[arg(long)]
        semantic: bool,
    },
    /// Inspect usage, importance and automatic recall eligibility without exporting text.
    Curate {
        #[arg(long)]
        project: String,
    },
    /// Enroll approved candidates, scan this project and suggest next steps.
    /// Never export bodies, resolve conflicts or publish changes.
    Manage {
        #[arg(long)]
        project: String,
        /// Repeat for each approved discovery ID. Omit to refresh registered roots only.
        #[arg(long, value_name = "CANDIDATE_ID")]
        accept: Vec<String>,
        #[command(flatten)]
        locations: Locations,
    },
    /// Inspect a grant and its last digest without creating or upgrading a store.
    Cursor {
        #[arg(long)]
        project: String,
        #[arg(long)]
        agent: String,
    },
    /// Authorize a raw Ed25519 public key (64 lowercase hex digits).
    Grant {
        #[arg(long)]
        project: String,
        #[arg(long)]
        root: String,
        #[arg(long)]
        public_key: String,
    },
    List {
        #[arg(long)]
        project: String,
    },
    /// Retire a grant and remove its observations from current status.
    Revoke {
        #[arg(long)]
        project: String,
        #[arg(long)]
        agent: String,
    },
}

#[derive(Subcommand)]
enum Evidence {
    /// End delivery of one superseded signed report, without recording usage.
    Terminate {
        #[arg(long, conflicts_with = "key_stdin")]
        project: String,
        /// The manager-approved SHA-256 digest of the signed payload.
        #[arg(long)]
        expected_digest: String,
    },
    /// Verify one signed envelope from stdin.
    Submit {
        #[arg(long, conflicts_with = "key_stdin")]
        project: String,
    },
    /// Process signed NDJSON from stdin until EOF, flushing one result per line.
    Serve {
        #[arg(long, conflicts_with = "key_stdin")]
        project: String,
    },
    /// Read one session report from stdin and persist validated observations.
    Record {
        #[arg(long, conflicts_with = "key_stdin")]
        project: String,
    },
    /// Show project slot counts and the next expiry without listing observations.
    Capacity {
        #[arg(long)]
        project: String,
    },
    /// List unexpired observations, including stale revisions.
    List {
        #[arg(long)]
        project: String,
        #[arg(long, value_name = "SESSION_REF")]
        session: Option<String>,
    },
    /// Remove this project's observations for one session reference.
    Forget {
        #[arg(long)]
        project: String,
        #[arg(long, value_name = "SESSION_REF")]
        session: String,
    },
    /// Delete this project's expired observations.
    PurgeExpired {
        #[arg(long)]
        project: String,
    },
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
    /// Read the ordinary before/after text of a current, unexecuted plan.
    Diff { plan_id: String },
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
    },
    List,
}

fn binding_pin(value: &str) -> std::result::Result<(String, u64), &'static str> {
    let (source, position) = value
        .rsplit_once('@')
        .ok_or("expected SOURCE_ID@POSITION")?;
    if source.is_empty() {
        return Err("expected source ID");
    }
    Ok((
        source.to_owned(),
        position.parse().map_err(|_| "expected binding position")?,
    ))
}

fn signed_reply(outcome: SignedOutcome) -> serde_json::Value {
    let mut reply = json!(outcome);
    reply["schema_version"] = json!(SCHEMA_VERSION);
    reply
}

fn serve<K>(store: &Store<'_, K>, project: &str) -> Result<()> {
    use chm::store::SIGNED_LIMIT;
    if project.trim().is_empty() {
        return Err(Error::InvalidInput);
    }
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        // Keep memory bounded even for an unterminated record. Wait for input
        // outside of all database transactions and registry/collector locks.
        let n = input
            .by_ref()
            .take(SIGNED_LIMIT as u64 + 2)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(());
        }
        if line.last() == Some(&b'\n') {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        } else if n > SIGNED_LIMIT {
            input.skip_until(b'\n')?;
        }
        let reply = match store.submit_evidence(project, &line) {
            Ok(outcome) => signed_reply(outcome),
            Err(error) => json!({"schema_version":SCHEMA_VERSION,"error":error.code()}),
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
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
    #[cfg(windows)]
    pub fn run_wsl(&self) -> Option<std::process::ExitCode> {
        if let Command::Wsl(target) = &self.command {
            let mut flags = Vec::new();
            if self.json {
                flags.push("--json");
            }
            if self.key_stdin {
                flags.push("--key-stdin");
            }
            if self.require_existing_state {
                flags.push("--require-existing-state");
            }
            if self.state_dir != Path::new(".chm") {
                flags.push("--state-dir");
                flags.push(self.state_dir.to_str()?);
            }
            return Some(target.run(&flags));
        }
        if !matches!(chm::wsl_path::selection(&self.state_dir), Ok(None)) {
            if self.json_errors() {
                crate::json_error("wsl-invalid-path");
            } else {
                eprintln!("Use chm wsl --distribution NAME -- --state-dir /linux/path memory ...");
            }
            return Some(std::process::ExitCode::FAILURE);
        }
        None
    }

    pub fn json_errors(&self) -> bool {
        self.json
            || matches!(self.command, Command::Memory(Memory::Recall { .. }))
            || matches!(
                self.command,
                Command::Memory(Memory::Context {
                    format: Some(Format::Json),
                    ..
                })
            )
    }

    pub fn run(&self) -> Result<()> {
        let command = match &self.command {
            Command::Memory(command) => command,
            #[cfg(windows)]
            Command::Wsl(_) => return Err(Error::InvalidInput),
        };
        if self.require_existing_state && !self.state_dir.is_dir() {
            return Err(Error::RootUnavailable);
        }
        // Global flags can appear on either side of a subcommand. Never
        // consume a key pipe as JSON, even with mixed flag placement.
        if self.key_stdin
            && matches!(
                command,
                Memory::LoadStatus {
                    evidence_stdin: true,
                    ..
                } | Memory::Agent(AgentCommand::Cards { .. })
                    | Memory::Evidence(
                        Evidence::Record { .. }
                            | Evidence::Submit { .. }
                            | Evidence::Serve { .. }
                            | Evidence::Terminate { .. }
                    )
            )
        {
            return Err(Error::InvalidInput);
        }
        if self.key_stdin
            && matches!(
                command,
                Memory::Conflicts(Conflicts::Resolve {
                    take: Take::Text,
                    ..
                })
            )
        {
            // Never interpret key bytes as replacement Markdown.
            return Err(Error::InvalidInput);
        }
        if let Memory::Root(root) = command {
            return self.root(root);
        }
        if let Memory::Recall {
            layered_codex,
            expand_codex,
            cwd,
            query,
            max_items,
            max_bytes,
            ..
        } = command
        {
            if self.key_stdin {
                return Err(Error::InvalidInput);
            }
            use chm::store::RecallRequest;
            let text = match query {
                None if expand_codex.is_some() => String::new(),
                Some(text) => text.clone(),
                None => {
                    let mut text = String::new();
                    std::io::stdin()
                        .lock()
                        .take(16385)
                        .read_to_string(&mut text)
                        .map_err(|_| Error::InvalidInput)?;
                    text
                }
            };
            let request = match expand_codex {
                Some(ticket) => RecallRequest::ExpandCodex(ticket),
                None if *layered_codex => RecallRequest::LayeredCodex(&text),
                None => RecallRequest::Full(&text),
            };
            let bytes =
                chm::store::recall_request(&self.state_dir, cwd, request, *max_items, *max_bytes)?;
            std::io::stdout().lock().write_all(&bytes)?;
            return Ok(());
        }
        #[cfg(windows)]
        if let Memory::WslList = command {
            return self.print_result("distributions", chm::wsl_sources::distributions()?);
        }
        if let Memory::Discover { locations, files } = command {
            return self.print_result("discovery", locations.discover(*files)?);
        }
        if let Memory::Agent(AgentCommand::Manage {
            project,
            accept,
            locations,
        }) = command
        {
            return self.manage(project, accept, locations);
        }
        if matches!(command, Memory::Agent(AgentCommand::Cards { .. })) {
            if !self.state_dir.join("memory.sqlite3").is_file() {
                return Err(Error::RootUnavailable);
            }
        } else if !matches!(command, Memory::Agent(AgentCommand::Cursor { .. })) {
            std::fs::create_dir_all(&self.state_dir)?;
        }
        let state = dunce::canonicalize(&self.state_dir)?;
        let _registry_guard = matches!(
            command,
            Memory::Projection(_) | Memory::Apply { .. } | Memory::Undo { .. }
        )
        .then(|| registry::read_lock(&state))
        .transpose()?;
        let roots = registry::list(&state)?.roots;
        // Opening SQLite may itself create files. Check every root, even when
        // the requested scan is limited to a different project.
        if roots.iter().any(|root| state.starts_with(root.path())) {
            return Err(Error::InvalidInput);
        }
        #[cfg(windows)]
        if let Memory::InitSystemKey = command {
            if self.key_stdin || !matches!(chm::wsl_path::selection(&state), Ok(None)) {
                return Err(Error::InvalidInput);
            }
            crate::pipe_key::init_system_key(&state)?;
            return self.print_result("initialized", true);
        }
        // Ingress must remain available even when opening the central store
        // would fail. The collector opens it only when delivery is attempted.
        if let Memory::Watch { once, interval_ms } = command {
            return self.watch(
                &state,
                &roots,
                Duration::from_millis(u64::from(*interval_ms)),
                *once,
            );
        }
        // Metadata commands never provision a key or unlock sealed snapshots.
        if matches!(
            command,
            Memory::Audit
                | Memory::Agent(_)
                | Memory::Evidence(_)
                | Memory::Diagnose { .. }
                | Memory::LoadStatus { .. }
                | Memory::Context { .. }
        ) {
            if let Memory::Agent(AgentCommand::Cursor { project, agent }) = command {
                return self.print_result(
                    "cursor",
                    read_agent_cursor(&state.join("memory.sqlite3"), project, agent)?,
                );
            }
            let vault = chm::vault::Vault::unconfigured(state.join("vault"), chm::keys::SystemKeys);
            if let Memory::Agent(AgentCommand::Cards {
                project,
                show,
                edit_stdin,
                apply,
            }) = command
            {
                if project.trim().is_empty() {
                    return Err(Error::InvalidInput);
                }
                // Finish reading before opening SQLite or taking any review locks.
                let edit = if *edit_stdin {
                    let mut bytes = Vec::new();
                    std::io::stdin()
                        .lock()
                        .take(4097)
                        .read_to_end(&mut bytes)
                        .map_err(|_| Error::InvalidInput)?;
                    if bytes.len() > 4096 || bytes.iter().all(u8::is_ascii_whitespace) {
                        return Err(Error::InvalidInput);
                    }
                    Some(bytes)
                } else {
                    None
                };
                // Keep the original path for component checks. Canonicalization
                // alone would silently accept a linked parent.
                let store = Store::open_for_cards(&self.state_dir.join("memory.sqlite3"), &vault)?;
                if dunce::canonicalize(&self.state_dir)? != state {
                    return Err(Error::Unstable);
                }
                if let Some(selection) = show {
                    return self.print_result("cards", store.show_card(project, selection)?);
                }
                return self.print_result(
                    "cards",
                    store.review_cards(project, edit.as_deref(), apply.as_deref())?,
                );
            }
            let store = Store::open(&state.join("memory.sqlite3"), &vault)?;
            return match command {
                Memory::Agent(subcommand) => match subcommand {
                    AgentCommand::Policy {
                        project,
                        expected,
                        edit,
                    } => {
                        store.edit_policy(project, expected, edit)?;
                        self.print_result("saved", true)
                    }
                    AgentCommand::Analyze {
                        project,
                        item,
                        semantic,
                    } => self.print_result(
                        "analysis",
                        crate::analysis::run(&state, project, item, *semantic)?,
                    ),
                    AgentCommand::Curate { project } => {
                        let mut report = json!(store.curate(project)?);
                        report["engines"] = crate::analysis::engines();
                        self.print_result("curation", report)
                    }
                    AgentCommand::Manage { .. } => unreachable!("handled before opening the store"),
                    AgentCommand::Cursor { .. } | AgentCommand::Cards { .. } => {
                        unreachable!("handled before opening the general store")
                    }
                    AgentCommand::Grant {
                        project,
                        root,
                        public_key,
                    } => self.print_result("agent", store.grant_agent(project, root, public_key)?),
                    AgentCommand::List { project } => {
                        self.print_result("items", store.agents(project)?)
                    }
                    AgentCommand::Revoke { project, agent } => {
                        self.print_result("agent", store.revoke_agent(project, agent)?)
                    }
                },
                Memory::Evidence(subcommand) => match subcommand {
                    Evidence::Submit { project } | Evidence::Terminate { project, .. } => {
                        let mut bytes = Vec::new();
                        std::io::stdin()
                            .lock()
                            .take(chm::store::SIGNED_LIMIT as u64 + 1)
                            .read_to_end(&mut bytes)?;
                        let outcome = if let Evidence::Terminate {
                            expected_digest, ..
                        } = subcommand
                        {
                            store.terminate_evidence(project, &bytes, expected_digest)?
                        } else {
                            store.submit_evidence(project, &bytes)?
                        };
                        let mut out = std::io::stdout().lock();
                        if self.json {
                            writeln!(out, "{}", signed_reply(outcome))?;
                        } else {
                            match outcome {
                                SignedOutcome::Receipt(receipt) => {
                                    writeln!(out, "{}", serde_json::to_string_pretty(&receipt)?)?
                                }
                                terminated => {
                                    writeln!(out, "{}", serde_json::to_string_pretty(&terminated)?)?
                                }
                            }
                        }
                        out.flush()?;
                        Ok(())
                    }
                    Evidence::Serve { project } => serve(&store, project),
                    Evidence::Record { project } => {
                        let report = SessionReport::read(std::io::stdin().lock())?;
                        self.print_result("receipt", store.record_evidence(project, report)?)
                    }
                    Evidence::Capacity { project } => {
                        self.print_result("capacity", store.evidence_capacity(project)?)
                    }
                    Evidence::List { project, session } => {
                        self.print_result("items", store.evidence(project, session.as_deref())?)
                    }
                    Evidence::Forget { project, session } => self.print_result(
                        "receipt",
                        json!({"deleted":store.forget_evidence(project,session)?}),
                    ),
                    Evidence::PurgeExpired { project } => self.print_result(
                        "receipt",
                        json!({"deleted":store.purge_expired_evidence(project)?}),
                    ),
                },
                Memory::Diagnose { project } => {
                    self.print_result("items", store.diagnose(project)?)
                }
                Memory::LoadStatus {
                    project,
                    evidence_stdin,
                    authenticated_only,
                    file_names,
                } => {
                    if *file_names {
                        return self.print_result("items", store.library_status(project)?);
                    }
                    if *authenticated_only {
                        return self.print_result("items", store.authenticated_status(project)?);
                    }
                    let evidence = evidence_stdin
                        .then(|| LoadEvidence::read(std::io::stdin().lock()))
                        .transpose()?;
                    self.print_result("items", store.load_status(project, evidence)?)
                }
                Memory::Context {
                    project,
                    ids,
                    expect_version,
                    expect_binding,
                    require_clean,
                    format,
                    max_items,
                    max_bytes,
                } => {
                    if *max_items == 0
                        || *max_bytes == 0
                        || self.json && matches!(format, Some(Format::Md))
                    {
                        return Err(Error::InvalidInput);
                    }
                    let format =
                        format.unwrap_or(if self.json { Format::Json } else { Format::Md });
                    let pack = store.context_with_policy(
                        project,
                        ids,
                        chm::store::ContextPolicy {
                            versions: expect_version,
                            bindings: expect_binding,
                            require_clean: *require_clean,
                        },
                    )?;
                    let bytes = context_output::render(&pack, format, *max_items, *max_bytes)?;
                    std::io::stdout().lock().write_all(&bytes)?;
                    Ok(())
                }
                Memory::Audit => self.print_result("events", store.audit()?),
                _ => unreachable!(),
            };
        }
        let vault = open_vault(&state, self.key_stdin)?;
        match command {
            Memory::Recover => {
                let report = Collector::open(&state, &vault)?.recover()?;
                return self.print_result("recovery", report);
            }
            Memory::Scan { project } => {
                let report = Collector::open(&state, &vault)?.scan(project.as_deref())?;
                if self.json {
                    println!(
                        "{}",
                        json!({"schema_version": SCHEMA_VERSION, "items": report.items, "gaps": report.gaps})
                    );
                } else {
                    for root in &report.gaps {
                        println!("gap\t{root}");
                    }
                    for item in &report.items {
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
            _ => {}
        }
        let mut store = Store::open(&state.join("memory.sqlite3"), &vault)?;
        let memories = match command {
            #[cfg(windows)]
            Memory::WslList | Memory::InitSystemKey => {
                unreachable!("handled before opening the store")
            }
            Memory::Recall { .. }
            | Memory::Discover { .. }
            | Memory::Root(_)
            | Memory::Scan { .. }
            | Memory::Watch { .. }
            | Memory::Recover
            | Memory::Diagnose { .. }
            | Memory::LoadStatus { .. }
            | Memory::Agent(_)
            | Memory::Evidence(_)
            | Memory::Context { .. }
            | Memory::Audit => {
                unreachable!("handled before the general command dispatcher")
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
            Memory::Projection(Projection::Diff { plan_id }) => {
                let target = store.projection_target(plan_id)?.ok_or(Error::Missing)?;
                let root = registered_root(&roots, &target.root_id)?;
                return self.print_result("diff", store.projection_diff(plan_id, root)?);
            }
            Memory::Apply {
                plan_id,
                require_exportable,
            } => {
                if let Some(target) = store.projection_target(plan_id)? {
                    let root = registered_root(&roots, &target.root_id)?;
                    let receipt = if *require_exportable {
                        store.apply_exportable(plan_id, root)?
                    } else {
                        store.apply(plan_id, root)?
                    };
                    return self.print_result("receipt", receipt);
                }
                if *require_exportable {
                    return Err(Error::ProjectionDenied);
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

    fn watch(
        &self,
        state: &Path,
        roots: &[RegisteredRoot],
        interval: Duration,
        once: bool,
    ) -> Result<()> {
        if roots.is_empty() && !once {
            return Err(Error::RootUnavailable);
        }
        let mut watcher = Watcher::new(roots);
        let vault = open_vault(state, self.key_stdin)?;
        let mut collector = Collector::open(state, &vault)?;
        collector.mark_restart()?;
        loop {
            let mut failure = None;
            for wake in watcher.next_batch(interval) {
                if wake.gap {
                    collector.mark_dirty(&wake.root_id)?;
                }
                if let Err(error) = collector.capture(&wake.root_id) {
                    // capture already persisted the dirty flag for this root.
                    // Try the remaining roots and drain successes before
                    // reporting a single unreadable root or locked key.
                    failure.get_or_insert(error);
                }
            }
            let report = collector.drain_with_gaps(!once || failure.is_none());
            if once {
                if let Some(error) = failure {
                    return Err(error);
                }
                return self.print_result("watch", report?);
            }
            let mut line = json!({"schema_version":SCHEMA_VERSION});
            if let Some(error) = failure {
                line["capture_error"] = json!(error.code());
            }
            match report {
                Ok(report) => line["watch"] = serde_json::to_value(report)?,
                Err(error) => line["delivery_error"] = json!(error.code()),
            }
            // One flushed record per batch, even while delivery is offline.
            let mut output = std::io::stdout().lock();
            writeln!(output, "{line}")?;
            output.flush()?;
        }
    }

    // Both output modes use the same redacted service views. In particular
    // previewing a merge must not expose bodies or vault references via Debug.
    fn print_result(&self, key: &str, view: impl serde::Serialize) -> Result<()> {
        let mut out = std::io::stdout().lock();
        if self.json {
            writeln!(
                out,
                "{}",
                json!({"schema_version": SCHEMA_VERSION, (key): view})
            )?;
        } else {
            writeln!(out, "{}", serde_json::to_string_pretty(&view)?)?;
        }
        out.flush()?;
        Ok(())
    }

    fn manage(&self, project: &str, accept: &[String], locations: &Locations) -> Result<()> {
        locations.enroll(&self.state_dir, project, accept, self.key_stdin)?;
        let state = dunce::canonicalize(&self.state_dir)?;
        let vault = open_vault(&state, self.key_stdin)?;
        let scan = Collector::open(&state, &vault)?.scan(Some(project))?;
        let roots = chm::collector::root_status(&state, project)?;
        let clean = roots.iter().all(|r| r.capture.clean());
        let store = Store::open(&state.join("memory.sqlite3"), &vault)?;
        let mut items = Vec::new();
        for entry in store.diagnose(project)? {
            let next = if entry.reasons.contains(&"restricted") {
                "keep-private"
            } else if entry.reasons.contains(&"open-conflict") {
                "review-conflict"
            } else if entry
                .reasons
                .iter()
                .any(|reason| matches!(*reason, "prepared" | "pending-input"))
            {
                "review-recovery"
            } else if !entry.reasons.is_empty() {
                "review-source"
            } else if !clean {
                "rescan"
            } else if !entry.duplicate_ids.is_empty() {
                "review-duplicates"
            } else {
                "review-context"
            };
            let mut item = json!(entry);
            item["next"] = json!(next);
            items.push(item);
        }
        self.print_result(
            "management",
            json!({
                "roots": roots, "scan": scan, "items": items,
            }),
        )
    }

    fn root(&self, command: &Root) -> Result<()> {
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
