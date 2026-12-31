use crate::model::{Binding, CanonicalRevision, Harness, RegisteredRoot, RenderedFile};
use crate::{Error, Result};

pub(super) const TARGET: &str = "shared.md";

impl Binding {
    /// The caller must establish ownership explicitly. Discovery never grants it.
    pub fn manager_owned(root: &RegisteredRoot, path: &str) -> Result<Self> {
        // Windows ACL replacement cannot preserve Linux ownership and mode.
        // A WSL share is an input, never a Windows publication target.
        #[cfg(windows)]
        if !matches!(crate::wsl_path::selection(root.path()), Ok(None)) {
            return Err(Error::ProjectionDenied);
        }
        if root.harness != Harness::Claude || path != TARGET {
            return Err(Error::InventoryOnly);
        }
        Ok(Self {
            root: root.clone(),
            relative: path.into(),
        })
    }
}

pub fn render(item: &CanonicalRevision, target: &Binding) -> Result<RenderedFile> {
    let dir = super::open_root(&target.root)?;
    match super::checked_metadata(&dir, &target.relative) {
        Ok(meta) if meta.is_file() => {
            // A case-insensitive lookup may resolve to an inventory-only alias.
            let mut exact = false;
            for entry in dir.entries()? {
                if entry?.file_name() == TARGET {
                    exact = true;
                    break;
                }
            }
            if !exact {
                return Err(Error::InventoryOnly);
            }
        }
        Err(Error::Missing) => {}
        Err(e) => return Err(e),
        _ => return Err(Error::UnsafePath),
    }
    std::str::from_utf8(&item.bytes).map_err(|_| Error::InvalidInput)?;
    Ok(RenderedFile {
        bytes: item.bytes.clone(),
    })
}
