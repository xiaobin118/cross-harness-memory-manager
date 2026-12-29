pub mod adapter;
pub mod model;
pub mod registry;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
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
