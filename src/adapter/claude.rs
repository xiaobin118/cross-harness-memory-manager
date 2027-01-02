use crate::model::{
    Binding, CanonicalRevision, Harness, RegisteredRoot, RenderedFile, ResourceRole,
};
use crate::{Error, Result};
use std::path::Path;

pub(super) const TARGET: &str = "shared.md";

pub(super) fn classify(root: &RegisteredRoot, path: &Path) -> Option<ResourceRole> {
    let name = path.to_str()?;
    if name == TARGET {
        return Some(ResourceRole::ClaudeShared);
    }
    if !root.claude_native() || name.starts_with('.') || name.eq_ignore_ascii_case(TARGET) {
        return None;
    }
    match name {
        "MEMORY.md" => Some(ResourceRole::ClaudeIndex),
        _ if name.ends_with(".md") => Some(ResourceRole::ClaudeTopic),
        _ => None,
    }
}

/// Metadata only. Recognize a single plain top-level type in a closed
/// frontmatter block. Never follow a link or interpret arbitrary YAML.
pub fn claude_memory_type(body: &str) -> Option<&'static str> {
    let mut lines = body.trim_start_matches('\u{feff}').lines();
    if lines.next()? != "---" {
        return None;
    }
    let mut kind = None;
    for line in lines {
        if line == "---" {
            return kind;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim_end() != "type" {
            continue;
        }
        if kind.is_some() {
            return None;
        }
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
            .unwrap_or(value);
        kind = Some(match value {
            "user" => "user",
            "feedback" => "feedback",
            "project" => "project",
            "reference" => "reference",
            _ => return None,
        });
    }
    None
}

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
