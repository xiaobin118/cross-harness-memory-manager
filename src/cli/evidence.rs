use super::Cli;
use chm::registry::SCHEMA_VERSION;
use chm::store::{SessionReport, SignedOutcome, Store};
use chm::{Error, Result};
use clap::Subcommand;
use serde_json::json;
use std::io::{BufRead, Read, Write};

#[derive(Subcommand)]
pub(super) enum Evidence {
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

impl Cli {
    pub(super) fn evidence<K>(&self, subcommand: &Evidence, store: &Store<'_, K>) -> Result<()> {
        match subcommand {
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
            Evidence::Serve { project } => serve(store, project),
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
        }
    }
}
