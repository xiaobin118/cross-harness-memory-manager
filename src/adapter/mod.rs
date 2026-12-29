mod claude;
mod codex;
mod dsh;

use crate::model::{Access, Descriptor, Harness, RegisteredRoot, SnapshotInput};
use crate::{Error, Result};
use cap_std::fs::{Dir, Metadata};
pub use claude::render;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path};
use std::time::Duration;

pub(crate) fn open_root(root: &RegisteredRoot) -> Result<Dir> {
    let dir = Dir::open_ambient_dir(root.path(), cap_std::ambient_authority())
        .map_err(|_| Error::RootUnavailable)?;
    let actual = dunce::canonicalize(root.path()).map_err(|_| Error::RootUnavailable)?;
    if actual != root.path() {
        return Err(Error::UnsafePath);
    }
    dir.entries().map_err(|_| Error::RootUnavailable)?;
    Ok(dir)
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

fn open_item(dir: &Dir, path: &Path) -> Result<File> {
    if !checked_metadata(dir, path)?.is_file() {
        return Err(Error::UnsafePath);
    }
    let file = dir.open(path).map_err(item_error)?.into_std();
    if !file.metadata()?.is_file() {
        return Err(Error::UnsafePath);
    }
    Ok(file)
}

// Only used for a single scan or while comparing two open handles. Never
// persist OS file numbers, which can be reused after a rename or deletion.
#[cfg(windows)]
fn file_key(file: &File) -> io::Result<(u64, u64)> {
    let info = winapi_util::file::information(file)?;
    Ok((info.volume_serial_number(), info.file_index()))
}

#[cfg(unix)]
fn file_key(file: &File) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

fn access(harness: Harness, path: &Path) -> Access {
    let known = match harness {
        Harness::Dsh => dsh::is_topic(path),
        Harness::Claude => path == Path::new(claude::TARGET),
        Harness::Codex => codex::is_artifact(path),
    };
    if known {
        Access::ReadOnly
    } else {
        Access::InventoryOnly
    }
}

pub fn discover(root: &RegisteredRoot) -> Result<Vec<Descriptor>> {
    let dir = open_root(root)?;
    let mut paths = Vec::new();
    for entry in dir.entries().map_err(|_| Error::RootUnavailable)? {
        let path = std::path::PathBuf::from(entry?.file_name());
        let meta = checked_metadata(&dir, &path)?;
        if meta.is_dir() {
            if root.harness == Harness::Codex && path == Path::new(codex::SUMMARIES) {
                for file in dir.read_dir(&path)? {
                    let child = path.join(file?.file_name());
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
    paths.sort();
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for path in paths {
        if seen.insert(file_key(&open_item(&dir, &path)?)?) {
            let access = access(root.harness, &path);
            items.push(Descriptor::new(root, path, access)?);
        }
    }
    Ok(items)
}

pub fn read(item: &Descriptor) -> Result<SnapshotInput> {
    read_with(item, || {})
}

fn read_with(item: &Descriptor, mut after_read: impl FnMut()) -> Result<SnapshotInput> {
    if item.access() == Access::InventoryOnly {
        return Err(Error::InventoryOnly);
    }
    for attempt in 0..3 {
        match read_once(item, &mut after_read) {
            Err(Error::Missing | Error::Unstable) if attempt < 2 => {
                std::thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
    unreachable!()
}

fn read_once(item: &Descriptor, after_read: &mut impl FnMut()) -> Result<SnapshotInput> {
    let dir = open_root(&item.root)?;
    let handle = open_item(&dir, item.path())?;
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
    Ok(SnapshotInput {
        source_id: item.source_id().clone(),
        fingerprint: Sha256::digest(&bytes).into(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn discard_replaced_handle_and_bound_retries() {
        let temp = tempfile::tempdir().unwrap();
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
