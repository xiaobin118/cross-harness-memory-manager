//! Local endpoint metadata only. No memory bodies or content hashes are persisted.
use crate::model::RegisteredRoot;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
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

pub fn list(state: &Path) -> Result<Registry> {
    match File::open(state.join("roots.json")) {
        Ok(file) => {
            let registry: Registry = serde_json::from_reader(file)?;
            if registry.schema_version != SCHEMA_VERSION {
                return Err(Error::InvalidInput);
            }
            for root in &registry.roots {
                root.validate_identity()?;
            }
            Ok(registry)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Registry {
            schema_version: SCHEMA_VERSION,
            roots: vec![],
        }),
        Err(e) => Err(e.into()),
    }
}

pub fn add(state: &Path, root: RegisteredRoot) -> Result<RegisteredRoot> {
    root.validate_identity()?;
    fs::create_dir_all(state)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(state.join("roots.lock"))?;
    lock.lock()?;
    let mut registry = list(state)?;
    if let Some(existing) = registry.roots.iter().find(|r| r.id() == root.id()) {
        return Ok(existing.clone());
    }
    registry.roots.push(root.clone());
    let mut tmp = NamedTempFile::new_in(state)?;
    serde_json::to_writer_pretty(&mut tmp, &registry)?;
    tmp.as_file().sync_all()?;
    tmp.persist(state.join("roots.json")).map_err(|e| e.error)?;
    Ok(root)
}
