use crate::model::{Binding, CanonicalRevision, Harness, RegisteredRoot, RenderedFile};
use crate::{Error, Result};

pub(super) const TARGET: &str = "shared.md";

impl Binding {
    /// The caller must establish ownership explicitly. Discovery never grants it.
    pub fn manager_owned(root: &RegisteredRoot, path: &str) -> Result<Self> {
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
        Ok(meta) if meta.is_file() => {}
        Err(Error::Missing) => {}
        Err(e) => return Err(e),
        _ => return Err(Error::UnsafePath),
    }
    std::str::from_utf8(&item.bytes).map_err(|_| Error::InvalidInput)?;
    Ok(RenderedFile {
        bytes: item.bytes.clone(),
    })
}
