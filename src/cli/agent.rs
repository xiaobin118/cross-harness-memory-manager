use super::Cli;
use crate::pipe_key::open_vault;
use chm::collector::Collector;
use chm::discovery::Locations;
use chm::store::{Store, read_agent_cursor};
use chm::{Error, Result};
use clap::Subcommand;
use serde_json::json;
use std::io::Read;
use std::path::Path;

#[derive(Subcommand)]
pub(super) enum AgentCommand {
    /// Review this project's layered recall cards in an existing library.
    #[command(visible_alias = "profile")]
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

impl Cli {
    pub(super) fn agent(&self, command: &AgentCommand, state: &Path) -> Result<()> {
        if let AgentCommand::Cursor { project, agent } = command {
            return self.print_result(
                "cursor",
                read_agent_cursor(&state.join("memory.sqlite3"), project, agent)?,
            );
        }
        let vault = chm::vault::Vault::unconfigured(state.join("vault"), chm::keys::SystemKeys);
        if let AgentCommand::Cards {
            project,
            show,
            edit_stdin,
            apply,
        } = command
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
        match command {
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
                crate::analysis::run(state, project, item, *semantic)?,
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
            AgentCommand::List { project } => self.print_result("items", store.agents(project)?),
            AgentCommand::Revoke { project, agent } => {
                self.print_result("agent", store.revoke_agent(project, agent)?)
            }
        }
    }

    pub(super) fn manage(
        &self,
        project: &str,
        accept: &[String],
        locations: &Locations,
    ) -> Result<()> {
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
}
