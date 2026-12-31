use super::Cli;
use chm::keys::KeyProvider;
use chm::model::RegisteredRoot;
use chm::store::Store;
use chm::{Error, Result};
use clap::Subcommand;
use serde_json::json;

#[derive(Subcommand)]
pub(super) enum Plans {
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
pub(super) enum Projection {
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

impl Plans {
    pub(super) fn needs_registry_lock(&self) -> bool {
        match self {
            Self::Merge { .. } => false,
            Self::Projection(_) | Self::Apply { .. } | Self::Undo { .. } => true,
        }
    }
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
    pub(super) fn plans<K: KeyProvider>(
        &self,
        command: &Plans,
        store: &mut Store<'_, K>,
        roots: &[RegisteredRoot],
    ) -> Result<()> {
        match command {
            Plans::Merge { sources, into } => {
                self.print_result("plan", store.plan_merge(sources, into.as_deref())?)
            }
            Plans::Projection(Projection::Bind {
                memory_id,
                root,
                path,
            }) => {
                let binding = store.bind(memory_id, registered_root(roots, root)?, path)?;
                self.print_result("binding", json!({"binding_id":binding}))
            }
            Plans::Projection(Projection::Plan { binding_id }) => {
                let target = store.projection_target(binding_id)?.ok_or(Error::Missing)?;
                let root = registered_root(roots, &target.root_id)?;
                self.print_result("plan", store.plan(binding_id, target.version, root)?)
            }
            Plans::Projection(Projection::Diff { plan_id }) => {
                let target = store.projection_target(plan_id)?.ok_or(Error::Missing)?;
                let root = registered_root(roots, &target.root_id)?;
                self.print_result("diff", store.projection_diff(plan_id, root)?)
            }
            Plans::Apply {
                plan_id,
                require_exportable,
            } => {
                if let Some(target) = store.projection_target(plan_id)? {
                    let root = registered_root(roots, &target.root_id)?;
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
                self.print_result("receipt", store.apply_merge(plan_id)?)
            }
            Plans::Undo { operation_id } => {
                let target = store
                    .projection_target(operation_id)?
                    .ok_or(Error::Missing)?;
                let root = registered_root(roots, &target.root_id)?;
                self.print_result("plan", store.undo(operation_id, root)?)
            }
        }
    }
}
