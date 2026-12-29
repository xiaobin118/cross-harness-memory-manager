pub mod adapter;
pub mod keys;
pub mod model;
pub mod registry;
pub mod vault;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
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
    #[error("invalid registry data: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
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
