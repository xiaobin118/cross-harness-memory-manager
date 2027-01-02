use super::Cli;
use crate::pipe_key::open_vault;
use chm::{
    Error, Result,
    store::{Store, extract::Selection},
};
use clap::Args;

#[derive(Args)]
pub(super) struct ExtractCodex {
    #[arg(long)]
    project: String,
    #[arg(long)]
    memory: String,
    #[arg(long)]
    version: u64,
    /// Registered DSH root in the same project. Never a path.
    #[arg(long)]
    target: String,
    /// Preview one candidate by one-based line. Omit to list safe templates.
    #[arg(long)]
    line: Option<usize>,
    /// Confirm the exact preview token and create the new topic.
    #[arg(long, requires = "line")]
    apply: Option<String>,
}

impl Cli {
    pub(super) fn extract_codex(&self, args: &ExtractCodex) -> Result<()> {
        // A review must never provision a new key or initialize a store.
        let state = &self.state_dir;
        if !state.join("key-id").is_file() {
            return Err(Error::KeyUnavailable);
        }
        let vault = open_vault(state, self.key_stdin)?;
        let store = Store::open_for_cards(&state.join("memory.sqlite3"), &vault)?;
        let request = Selection {
            project: &args.project,
            memory: &args.memory,
            version: args.version,
            target: &args.target,
            line: args.line,
        };
        self.print_result(
            "extraction",
            store.extract_codex(request, args.apply.as_deref())?,
        )
    }
}
