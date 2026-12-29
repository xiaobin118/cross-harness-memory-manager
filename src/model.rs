use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Dsh,
    Claude,
    Codex,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredRoot {
    id: String,
    pub(crate) harness: Harness,
    project: String,
    pub(crate) path: PathBuf,
}

impl fmt::Debug for RegisteredRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisteredRoot")
            .field("harness", &self.harness)
            .finish_non_exhaustive()
    }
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

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceId(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    ReadOnly,
    InventoryOnly,
}

/// Describes the observed artifact only. It grants no sharing or writing rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceRole {
    DshTopic,
    ClaudeShared,
    CodexHandbook,
    CodexAggregate,
    CodexSummary,
    CodexRolloutSummary,
}

pub struct Descriptor {
    pub(crate) root: RegisteredRoot,
    relative: PathBuf,
    source_id: SourceId,
    pub(crate) role: Option<ResourceRole>,
}

impl fmt::Debug for Descriptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Descriptor")
            .field("role", &self.role)
            .finish_non_exhaustive()
    }
}

impl Descriptor {
    pub(crate) fn new(
        root: &RegisteredRoot,
        relative: PathBuf,
        role: Option<ResourceRole>,
    ) -> Result<Self> {
        let source_id = SourceId(identity(("source-v1", root.id(), &relative))?);
        Ok(Self {
            root: root.clone(),
            relative,
            source_id,
            role,
        })
    }

    pub fn source_id(&self) -> &SourceId {
        &self.source_id
    }
    pub fn path(&self) -> &Path {
        &self.relative
    }
    pub fn access(&self) -> Access {
        match self.role {
            Some(_) => Access::ReadOnly,
            None => Access::InventoryOnly,
        }
    }
}

/// Source metadata captured with the bytes. Paths may themselves be sensitive.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotEvidence {
    pub root_id: String,
    pub relative_path: PathBuf,
    pub harness: Harness,
    pub rule_version: u32,
    pub role: ResourceRole,
}

impl fmt::Debug for SnapshotEvidence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SnapshotEvidence")
            .field("role", &self.role)
            .field("rule_version", &self.rule_version)
            .finish_non_exhaustive()
    }
}

pub struct SnapshotInput {
    // Only adapter reads can start unclassified. Restoring a sealed snapshot
    // must never silently downgrade it on its next write.
    pub(crate) must_seal: bool,
    pub source_id: SourceId,
    pub evidence: SnapshotEvidence,
    pub bytes: Vec<u8>,
    pub fingerprint: [u8; 32],
}

impl fmt::Debug for SnapshotInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SnapshotInput")
            .field("evidence", &self.evidence)
            .finish_non_exhaustive()
    }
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
