use super::Cli;
use chm::application::recall::{RecallRequest, recall_request};
use chm::{Error, Result};
use clap::Args;
use std::io::{Read, Write};
use std::path::PathBuf;

#[derive(Args)]
pub(super) struct Recall {
    /// Working directory resolved against the trusted state/recall.json.
    #[arg(long, default_value = ".")]
    cwd: PathBuf,
    #[arg(
        long,
        required_unless_present_any = ["query_stdin", "expand_codex"],
        conflicts_with = "query_stdin",
        allow_hyphen_values = true
    )]
    query: Option<String>,
    /// Read up to 16 KiB of UTF-8 task text without exposing it in argv.
    #[arg(long, conflicts_with = "key_stdin")]
    query_stdin: bool,
    /// Return only reviewed hints for the mapped task, with no expansion tickets.
    #[arg(long, conflicts_with_all = ["layered_codex","expand_codex"])]
    profile: bool,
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
}

impl Cli {
    pub(super) fn recall(&self, args: &Recall) -> Result<()> {
        let Recall {
            layered_codex,
            expand_codex,
            cwd,
            query,
            max_items,
            max_bytes,
            ..
        } = args;
        if self.key_stdin {
            return Err(Error::InvalidInput);
        }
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
            None if args.profile => RecallRequest::Profile(&text),
            None if *layered_codex => RecallRequest::LayeredCodex(&text),
            None => RecallRequest::Full(&text),
        };
        let bytes = recall_request(&self.state_dir, cwd, request, *max_items, *max_bytes)?;
        std::io::stdout().lock().write_all(&bytes)?;
        Ok(())
    }
}
