//! Local endpoint metadata only. No memory bodies or content hashes are persisted.
use crate::adapter::CODEX_SUMMARIES;
use crate::model::{Harness, RegisteredRoot};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;
use tempfile::NamedTempFile;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct Registry {
    schema_version: u32,
    pub roots: Vec<RegisteredRoot>,
}

/// Check the full registry before filtering by project. RegisteredRoot::new
/// canonicalizes the paths, so an offline root still reserves its directories.
/// The ordinary adapters read immediate children only. Codex also reads the
/// rollout directory, where a second adapter could bypass mandatory sealing.
pub fn validate_roots(roots: &[RegisteredRoot]) -> Result<()> {
    let mut protected = HashSet::new();
    for root in roots {
        root.validate_identity()?;
        if root.harness() == Harness::Codex {
            protected.insert(root.path().to_owned());
            protected.insert(root.path().join(CODEX_SUMMARIES));
        }
    }
    if roots
        .iter()
        .any(|root| root.harness() != Harness::Codex && protected.contains(root.path()))
    {
        return Err(Error::ScopeMismatch);
    }
    Ok(())
}

pub fn list(state: &Path) -> Result<Registry> {
    match File::open(state.join("roots.json")) {
        Ok(file) => {
            let registry: Registry = serde_json::from_reader(file)?;
            if registry.schema_version != SCHEMA_VERSION {
                return Err(Error::InvalidInput);
            }
            validate_roots(&registry.roots)?;
            Ok(registry)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Registry {
            schema_version: SCHEMA_VERSION,
            roots: vec![],
        }),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn lock_file(state: &Path) -> Result<File> {
    Ok(File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(state.join("roots.lock"))?)
}

/// Keep registrations stable while checking ownership and publishing a plan.
pub fn read_lock(state: &Path) -> Result<File> {
    let lock = lock_file(state)?;
    lock.lock_shared()?;
    Ok(lock)
}

pub fn add(state: &Path, root: RegisteredRoot) -> Result<RegisteredRoot> {
    register(state, std::slice::from_ref(&root), false)?
        .roots
        .into_iter()
        .find(|item| item.id() == root.id())
        .ok_or(Error::Missing)
}

/// Commit a reviewed batch under one lock. Automated enrollment must never
/// give a second project or adapter ownership of an existing endpoint.
pub(crate) fn enroll(state: &Path, roots: &[RegisteredRoot]) -> Result<()> {
    register(state, roots, true).map(|_| ())
}

fn register(state: &Path, roots: &[RegisteredRoot], exclusive: bool) -> Result<Registry> {
    for root in roots {
        root.validate_identity()?;
    }
    fs::create_dir_all(state)?;
    let lock = lock_file(state)?;
    lock.lock()?;
    let mut registry = list(state)?;
    let mut changed = false;
    for root in roots {
        if exclusive
            && registry
                .roots
                .iter()
                .any(|old| old.path() == root.path() && old.id() != root.id())
        {
            return Err(Error::ScopeMismatch);
        }
        if let Some(old) = registry.roots.iter_mut().find(|old| old.id() == root.id()) {
            // Automated enrollment and repeated ordinary registrations never
            // implicitly broaden or reset the selected read policy.
            if !exclusive && root.claude_native() && !old.claude_native() {
                *old = root.clone();
                changed = true;
            }
        } else {
            registry.roots.push(root.clone());
            changed = true;
        }
    }
    if !changed {
        return Ok(registry);
    }
    validate_roots(&registry.roots)?;
    let mut tmp = NamedTempFile::new_in(state)?;
    serde_json::to_writer_pretty(&mut tmp, &registry)?;
    tmp.as_file().sync_all()?;
    tmp.persist(state.join("roots.json")).map_err(|e| e.error)?;
    Ok(registry)
}
