use super::Cli;
use chm::{Error, Result, store::activity};
use clap::Subcommand;
use serde::{Serialize, de::DeserializeOwned};
use std::{io::Read, path::PathBuf};

#[derive(Subcommand)]
pub(super) enum Activity {
    /// Record one host's recall metadata from stdin under the mapped workspace.
    Record {
        #[arg(long)]
        cwd: PathBuf,
    },
    /// Confirm that a trusted observer saw this consumer's exact delivery.
    Observe {
        #[arg(long)]
        project: String,
        #[arg(long)]
        task: String,
    },
    /// Attach one immutable local assessment from stdin.
    Assess {
        #[arg(long)]
        project: String,
        #[arg(long)]
        task: String,
    },
    /// Show recent reports. These observations never affect recall ranking.
    List {
        #[arg(long)]
        project: String,
    },
    /// Forget an individual report including its assessment.
    Forget {
        #[arg(long)]
        project: String,
        #[arg(long)]
        task: String,
    },
}

fn input<T: DeserializeOwned + Serialize>() -> Result<T> {
    let mut data = vec![];
    std::io::stdin().lock().take(8193).read_to_end(&mut data)?;
    if data.len() > 8192 {
        return Err(Error::InvalidInput);
    }
    let result: T = serde_json::from_slice(&data).map_err(|_| Error::InvalidInput)?;
    // Serde also accepts positional structs and object-shaped unit variants.
    if serde_json::to_value(&result)? != serde_json::from_slice::<serde_json::Value>(&data)? {
        return Err(Error::InvalidInput);
    }
    Ok(result)
}

impl Cli {
    pub(super) fn activity(&self, action: &Activity) -> Result<()> {
        if self.key_stdin {
            return Err(Error::InvalidInput);
        }
        let state = &self.state_dir;
        match action {
            Activity::Record { cwd } => {
                self.print_result("task", activity::record(state, cwd, input()?)?)
            }
            Activity::Observe { project, task } => {
                self.print_result("task", activity::observe(state, project, task, input()?)?)
            }
            Activity::Assess { project, task } => {
                self.print_result("task", activity::assess(state, project, task, input()?)?)
            }
            Activity::List { project } => {
                self.print_result("items", activity::list(state, project)?)
            }
            Activity::Forget { project, task } => {
                self.print_result("deleted", activity::forget(state, project, task)?)
            }
        }
    }
}
