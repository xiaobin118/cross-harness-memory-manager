mod claude;
mod codex;
mod dsh;

use crate::model::{
    Descriptor, Harness, RegisteredRoot, ResourceRole, SnapshotEvidence, SnapshotInput, SourceId,
};
use crate::{Error, Result};
use cap_std::fs::{Dir, Metadata};
pub use claude::{claude_memory_type, render};
pub(crate) use codex::SUMMARIES as CODEX_SUMMARIES;
use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path};
use std::time::Duration;

pub(crate) fn open_root(root: &RegisteredRoot) -> Result<Dir> {
    root.validate_identity()?;
    #[cfg(windows)]
    let guest = crate::wsl_path::selection(root.path())
        .ok()
        .flatten()
        .is_some();
    #[cfg(windows)]
    if guest && !crate::model::check_components(root.path())? {
        return Err(Error::RootUnavailable);
    }
    let dir = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority())
        .map_err(|_| Error::RootUnavailable)?;
    let actual = dunce::canonicalize(root.path()).map_err(|_| Error::RootUnavailable)?;
    if actual != root.path() {
        return Err(Error::UnsafePath);
    }
    #[cfg(windows)]
    if guest {
        std::fs::read_dir(root.path()).map_err(|_| Error::RootUnavailable)?;
        return Ok(dir);
    }
    dir.entries().map_err(|_| Error::RootUnavailable)?;
    Ok(dir)
}

// cap-std enumerates "dir/." on Windows. The WSL redirector rejects that
// spelling. Enumerate names only, verify the directory before and after,
// and still open every child through the checked directory capability.
fn names(dir: &Dir, path: &Path) -> Result<Vec<std::ffi::OsString>> {
    #[cfg(windows)]
    if crate::wsl_path::selection(path).ok().flatten().is_some() {
        let expected = file_key(&dir.try_clone()?.into_std_file())?;
        let verify = || -> Result<()> {
            if !crate::model::check_components(path)? {
                return Err(Error::Unstable);
            }
            let latest = Dir::open_ambient_dir(path, cap_std::ambient_authority())?;
            if file_key(&latest.into_std_file())? != expected {
                return Err(Error::Unstable);
            }
            Ok(())
        };
        verify()?;
        let mut entries = Vec::new();
        for item in std::fs::read_dir(path)? {
            let name = item?.file_name();
            if name.to_string_lossy().contains([':', '\\', '/']) {
                return Err(Error::UnsafePath);
            }
            entries.push(name);
        }
        verify()?;
        return Ok(entries);
    }
    #[cfg(not(windows))]
    let _ = path;
    dir.entries()?
        .map(|entry| Ok(entry.map_err(item_error)?.file_name()))
        .collect()
}

fn item_error(err: io::Error) -> Error {
    match err.kind() {
        io::ErrorKind::NotFound => Error::Missing,
        _ => Error::Io(err),
    }
}

// Check each component, including parents that may have changed since discovery.
// All file access is also relative to an opened directory capability.
fn checked_metadata(dir: &Dir, path: &Path) -> Result<Metadata> {
    let mut current = std::path::PathBuf::new();
    let mut components = path.components().peekable();
    while let Some(part) = components.next() {
        let Component::Normal(name) = part else {
            return Err(Error::UnsafePath);
        };
        current.push(name);
        let meta = dir.symlink_metadata(&current).map_err(item_error)?;
        if meta.is_symlink() {
            return Err(Error::UnsafePath);
        }
        #[cfg(windows)]
        if cap_std::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Err(Error::UnsafePath);
        }
        if components.peek().is_none() {
            return Ok(meta);
        }
        if !meta.is_dir() {
            return Err(Error::UnsafePath);
        }
    }
    Err(Error::UnsafePath)
}

pub(crate) fn open_item(dir: &Dir, path: &Path) -> Result<File> {
    if !checked_metadata(dir, path)?.is_file() {
        return Err(Error::UnsafePath);
    }
    let file = dir.open(path).map_err(item_error)?.into_std();
    if !file.metadata()?.is_file() {
        return Err(Error::UnsafePath);
    }
    Ok(file)
}

// A second name may live outside the current project or under a mandatory
// encryption policy. Never infer ordinary classification from just one alias.
#[cfg(windows)]
pub(crate) fn multiple_links(file: &File) -> io::Result<bool> {
    Ok(winapi_util::file::information(file)?.number_of_links() > 1)
}

#[cfg(unix)]
pub(crate) fn multiple_links(file: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink() > 1)
}

// Only used for a single scan or while comparing two open handles. Never
// persist OS file numbers, which can be reused after a rename or deletion.
#[cfg(windows)]
pub(crate) fn file_key(file: &File) -> io::Result<(u64, u64)> {
    let info = winapi_util::file::information(file)?;
    Ok((info.volume_serial_number(), info.file_index()))
}

#[cfg(unix)]
pub(crate) fn file_key(file: &File) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

pub(crate) const RULE_VERSION: u32 = 1;

/// All currently supported roles use whole UTF-8 Markdown. Keep the raw
/// snapshot for byte preconditions, normalizing only CRLF for comparison.
pub(crate) fn normalized(input: &SnapshotInput) -> Result<String> {
    if input.evidence.rule_version != RULE_VERSION {
        return Err(Error::InventoryOnly);
    }
    Ok(std::str::from_utf8(&input.bytes)
        .map_err(|_| Error::InventoryOnly)?
        .replace("\r\n", "\n"))
}

/// Shared classification for discovery, watch and provenance checks.
/// Paths are relative to the registered directory. No content is read here.
pub fn classify(root: &RegisteredRoot, path: &Path) -> Option<ResourceRole> {
    if path
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        || (root.harness() != Harness::Codex && path.file_name()? != path.as_os_str())
    {
        return None;
    }
    match root.harness() {
        Harness::Dsh if dsh::is_topic(path) => Some(ResourceRole::DshTopic),
        Harness::Claude => claude::classify(root, path),
        Harness::Codex if codex::is_artifact(path) => match path.to_str()? {
            "MEMORY.md" => Some(ResourceRole::CodexHandbook),
            "raw_memories.md" => Some(ResourceRole::CodexAggregate),
            "memory_summary.md" => Some(ResourceRole::CodexSummary),
            _ if path.parent() == Some(Path::new(codex::SUMMARIES)) => {
                Some(ResourceRole::CodexRolloutSummary)
            }
            _ => None,
        },
        _ => None,
    }
}

pub fn discover(root: &RegisteredRoot) -> Result<Vec<Descriptor>> {
    Ok(discover_for_capture(root)?.items)
}

pub(crate) struct Discovery {
    pub items: Vec<Descriptor>,
    /// Include every linked path, even aliases omitted from the body scan.
    pub linked: Vec<SourceId>,
}

pub(crate) fn discover_for_capture(root: &RegisteredRoot) -> Result<Discovery> {
    discover_with(root, Inventory::UniqueFiles, || {})
}

/// A hard link may sort before a tracked path. Checking for deletion requires
/// every safe name, including names omitted from the deduplicated import.
pub(crate) fn present_sources(root: &RegisteredRoot) -> Result<BTreeSet<String>> {
    Ok(discover_with(root, Inventory::AllPaths, || {})?
        .items
        .into_iter()
        .map(|item| item.source_id().as_str().to_owned())
        .collect())
}

#[derive(Clone, Copy)]
enum Inventory {
    UniqueFiles,
    AllPaths,
}

fn discover_with(
    root: &RegisteredRoot,
    inventory: Inventory,
    mut after_enumeration: impl FnMut(),
) -> Result<Discovery> {
    retry(
        || match discover_once(root, inventory, &mut after_enumeration) {
            // A directory changed under us. Do not report a partial inventory or
            // treat an editor's temporary filename as a confirmed deletion.
            Err(Error::Missing) => Err(Error::Unstable),
            result => result,
        },
    )
}

fn discover_once(
    root: &RegisteredRoot,
    inventory: Inventory,
    after_enumeration: &mut impl FnMut(),
) -> Result<Discovery> {
    let dir = open_root(root)?;
    let mut paths = Vec::new();
    for entry in names(&dir, root.path())? {
        let path = std::path::PathBuf::from(entry);
        let meta = checked_metadata(&dir, &path)?;
        if meta.is_dir() {
            if root.harness == Harness::Codex && path == Path::new(CODEX_SUMMARIES) {
                let subdir = dir.open_dir(&path).map_err(item_error)?;
                for file in names(&subdir, &root.path().join(&path))? {
                    let child = path.join(file);
                    if checked_metadata(&dir, &child)?.is_file() {
                        paths.push(child);
                    }
                }
            }
        } else if meta.is_file() {
            paths.push(path);
        }
    }
    // Keep a deterministic representative for hard links without holding
    // an open descriptor for every file in a large directory.
    after_enumeration();
    paths.sort();
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let mut linked = Vec::new();
    for path in paths {
        let (key, multiple) = inventory_key(&dir, &path)?;
        if multiple && matches!(inventory, Inventory::UniqueFiles) {
            linked.push(SourceId::derive(root.id(), &path)?);
        }
        if matches!(inventory, Inventory::AllPaths) || seen.insert(key) {
            let role = classify(root, &path);
            items.push(Descriptor::new(root, path, role)?);
        }
    }
    Ok(Discovery { items, linked })
}

fn inventory_key(dir: &Dir, path: &Path) -> Result<((u64, u64), bool)> {
    let meta = checked_metadata(dir, path)?;
    if !meta.is_file() {
        return Err(Error::Unstable);
    }
    #[cfg(unix)]
    {
        use cap_std::fs::MetadataExt;
        Ok(((meta.dev(), meta.ino()), meta.nlink() > 1))
    }
    #[cfg(windows)]
    {
        use cap_std::fs::{OpenOptions, OpenOptionsExt};
        // FILE_READ_ATTRIBUTES suffices to identify aliases, even if reading
        // the file body is denied.
        let file = dir
            .open_with(path, OpenOptions::new().access_mode(0x80))
            .map_err(item_error)?;
        let info = winapi_util::file::information(file.into_std())?;
        Ok((
            (info.volume_serial_number(), info.file_index()),
            info.number_of_links() > 1,
        ))
    }
}

pub fn read(item: &Descriptor) -> Result<SnapshotInput> {
    read_with(item, || {})
}

fn read_with(item: &Descriptor, mut after_read: impl FnMut()) -> Result<SnapshotInput> {
    retry(|| read_once(item, &mut after_read))
}

fn retry<T>(mut operation: impl FnMut() -> Result<T>) -> Result<T> {
    for _ in 0..2 {
        match operation() {
            Err(Error::Missing | Error::Unstable) => {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
    operation()
}

fn read_once(item: &Descriptor, after_read: &mut impl FnMut()) -> Result<SnapshotInput> {
    let role = item.role.ok_or(Error::InventoryOnly)?;
    let dir = open_root(&item.root)?;
    let handle = open_item(&dir, item.path())?;
    let linked = multiple_links(&handle)?;
    let before = handle.metadata()?;
    let mut bytes = Vec::new();
    (&handle)
        .take(before.len().saturating_add(1))
        .read_to_end(&mut bytes)?;
    after_read();
    let current = open_item(&open_root(&item.root)?, item.path())?;
    let after = current.metadata()?;
    if file_key(&handle)? != file_key(&current)?
        || before.len() != after.len()
        || before.len() != bytes.len() as u64
        || before.modified()? != after.modified()?
    {
        return Err(Error::Unstable);
    }
    std::str::from_utf8(&bytes).map_err(|_| Error::InventoryOnly)?;
    SnapshotInput::capture(
        item.source_id().clone(),
        SnapshotEvidence {
            root_id: item.root.id().to_owned(),
            scope: Some(crate::model::project_scope(item.root.project())),
            relative_path: item.path().to_owned(),
            harness: item.root.harness(),
            rule_version: RULE_VERSION,
            role,
        },
        bytes,
        linked || multiple_links(&current)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn test_dir() -> tempfile::TempDir {
        tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap()
    }

    #[test]
    fn rescan_if_save_renames_a_temporary_file_during_enumeration() {
        let temp = test_dir();
        let saving = temp.path().join("saving.tmp");
        let path = temp.path().join("topic.md");
        fs::write(&saving, b"new").unwrap();
        let root = RegisteredRoot::new(Harness::Dsh, "demo", temp.path()).unwrap();
        let mut scans = 0;
        let discovery = discover_with(&root, Inventory::UniqueFiles, || {
            scans += 1;
            if scans == 1 {
                fs::rename(&saving, &path).unwrap();
            }
        })
        .unwrap();
        assert_eq!(scans, 2);
        assert_eq!(read(&discovery.items[0]).unwrap().bytes, b"new");
    }

    #[test]
    fn discard_replaced_handle_and_bound_retries() {
        let temp = test_dir();
        let path = temp.path().join("topic.md");
        fs::write(&path, b"old").unwrap();
        let root = RegisteredRoot::new(Harness::Dsh, "demo", temp.path()).unwrap();
        let item = discover(&root).unwrap().remove(0);
        let replace = || {
            let saved = temp.path().join("saved.tmp");
            fs::write(&saved, b"new").unwrap();
            fs::rename(saved, &path).unwrap();
        };
        let mut attempts = 0;
        let snapshot = read_with(&item, || {
            attempts += 1;
            if attempts == 1 {
                replace();
            }
        })
        .unwrap();
        assert_eq!(attempts, 2);
        assert_eq!(snapshot.bytes, b"new");
        assert_eq!(
            read_with(&item, replace).unwrap_err().code(),
            "unstable-read"
        );
    }
}
