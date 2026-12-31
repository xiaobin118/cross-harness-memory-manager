pub mod adapter;
pub mod application;
pub mod collector;
pub mod discovery;
mod domain;
mod file_ops;
pub mod keys;
pub mod model;
pub mod projection;
pub mod reconcile;
pub mod registry;
pub mod review;
pub mod store;
pub mod vault;
pub mod watch;
#[cfg(windows)]
pub mod wsl_path;
#[cfg(windows)]
pub mod wsl_sources;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("WSL or the selected distribution is unavailable")]
    WslUnavailable,
    #[error("recall policy changed, reload the project before editing")]
    PolicyChanged,
    #[error("local curation environment, selection or model unavailable")]
    AnalysisUnavailable,
    #[error("agent grant or signature rejected")]
    AgentDenied,
    #[error("project evidence limit reached, forget a session or purge expired evidence")]
    EvidenceFull,
    #[error("target policy does not authorize a plaintext projection")]
    ProjectionDenied,
    #[error("database operation failed")]
    Database,
    #[error("unsupported database schema or SQLite configuration")]
    DatabaseIncompatible,
    #[error("event id already identifies another decision")]
    EventIdConflict,
    #[error("expected revision does not match the current head")]
    StaleVersion,
    #[error("a selected root needs a successful scan and delivery")]
    CaptureNotClean,
    #[error("the reported binding position has been superseded")]
    StaleBinding,
    #[error("the signed report has no superseded endpoint")]
    NotStale,
    #[error("delivery does not follow the confirmed stream prefix")]
    SequenceGap,
    #[error("source or project scope does not match")]
    ScopeMismatch,
    #[error("key store access is locked")]
    KeyLocked,
    #[error("key or system store is unavailable")]
    KeyUnavailable,
    #[error("system randomness unavailable")]
    RandomUnavailable,
    #[error("snapshot authentication failed")]
    AuthenticationFailed,
    #[error("snapshot is unavailable")]
    SnapshotMissing,
    #[error("registered directory is unavailable")]
    RootUnavailable,
    #[error("item no longer exists under the available root")]
    Missing,
    #[error("item changed during read, retry without advancing the cursor")]
    Unstable,
    #[error("link, special file, or unsupported path")]
    UnsafePath,
    #[error("unrecognized or unmanaged format")]
    InventoryOnly,
    #[error("invalid project or state schema")]
    InvalidInput,
    #[error("filesystem operation failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid serialized state")]
    Json(#[from] serde_json::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        // Never include SQL arguments, file paths or indexed text in CLI errors.
        Self::Database
    }
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::WslUnavailable => "wsl-unavailable",
            Self::PolicyChanged => "policy-changed",
            Self::AnalysisUnavailable => "analysis-unavailable",
            Self::AgentDenied => "agent-denied",
            Self::EvidenceFull => "evidence-full",
            Self::ProjectionDenied => "projection-denied",
            Self::Database => "database",
            Self::DatabaseIncompatible => "database-incompatible",
            Self::EventIdConflict => "event-id-conflict",
            Self::StaleVersion => "stale-version",
            Self::CaptureNotClean => "capture-not-clean",
            Self::StaleBinding => "stale-binding",
            Self::NotStale => "not-stale",
            Self::SequenceGap => "sequence-gap",
            Self::ScopeMismatch => "scope-mismatch",
            Self::KeyLocked => "key-locked",
            Self::KeyUnavailable => "key-unavailable",
            Self::RandomUnavailable => "random-unavailable",
            Self::AuthenticationFailed => "authentication-failed",
            Self::SnapshotMissing => "snapshot-missing",
            Self::RootUnavailable => "root-unavailable",
            Self::Missing => "item-missing",
            Self::Unstable => "unstable-read",
            Self::UnsafePath => "unsafe-path",
            Self::InventoryOnly => "inventory-only",
            Self::InvalidInput => "invalid-input",
            Self::Io(_) => "io",
            Self::Json(_) => "json",
        }
    }
}
