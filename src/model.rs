use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Dsh,
    Claude,
    Codex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredRoot {
    id: String,
    pub(crate) harness: Harness,
    project: String,
    pub(crate) path: PathBuf,
}

// JSON tuples preserve field boundaries even when paths and labels contain separators.
fn identity(fields: impl Serialize) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&fields)?)
    ))
}

impl RegisteredRoot {
    pub fn new(harness: Harness, project: &str, path: &Path) -> Result<Self> {
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        // Canonicalizing first would silently accept a link in an intermediate
        // directory as part of the trusted root.
        let mut prefix = PathBuf::new();
        for component in path.components() {
            prefix.push(component);
            if !matches!(component, std::path::Component::Normal(_)) {
                continue;
            }
            let meta = std::fs::symlink_metadata(&prefix).map_err(|_| Error::RootUnavailable)?;
            if meta.is_symlink() {
                return Err(Error::UnsafePath);
            }
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                return Err(Error::UnsafePath);
            }
        }
        let path = dunce::canonicalize(path).map_err(|_| Error::RootUnavailable)?;
        let id = identity(("root-v1", harness, project, &path))?;
        let root = Self {
            id,
            harness,
            project: project.into(),
            path,
        };
        crate::adapter::open_root(&root)?;
        Ok(root)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn validate_identity(&self) -> Result<()> {
        if !self.path.is_absolute()
            || self.project.trim().is_empty()
            || self.id != identity(("root-v1", self.harness, &self.project, &self.path))?
        {
            return Err(Error::InvalidInput);
        }
        Ok(())
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn project(&self) -> &str {
        &self.project
    }
    pub fn harness(&self) -> Harness {
        self.harness
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct SourceId(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    ReadOnly,
    InventoryOnly,
}

#[derive(Debug)]
pub struct Descriptor {
    pub(crate) root: RegisteredRoot,
    relative: PathBuf,
    source_id: SourceId,
    access: Access,
}

impl Descriptor {
    pub(crate) fn new(root: &RegisteredRoot, relative: PathBuf, access: Access) -> Result<Self> {
        let source_id = SourceId(identity(("source-v1", root.id(), &relative))?);
        Ok(Self {
            root: root.clone(),
            relative,
            source_id,
            access,
        })
    }

    pub fn source_id(&self) -> &SourceId {
        &self.source_id
    }
    pub fn path(&self) -> &Path {
        &self.relative
    }
    pub fn access(&self) -> Access {
        self.access
    }
}

#[derive(Debug)]
pub struct SnapshotInput {
    pub source_id: SourceId,
    pub bytes: Vec<u8>,
    pub fingerprint: [u8; 32],
}

pub struct CanonicalRevision {
    pub bytes: Vec<u8>,
}

pub struct Binding {
    pub(crate) root: RegisteredRoot,
    pub(crate) relative: PathBuf,
}

pub struct RenderedFile {
    pub bytes: Vec<u8>,
}
