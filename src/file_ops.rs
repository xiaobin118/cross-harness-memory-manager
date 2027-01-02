//! Reviewed topic creation and manager-owned Claude publication. For Claude the caller holds
//! the writer lock and has already committed a durable backup. Rechecking the
//! baseline catches drift but cannot arbitrate an uncooperative external writer.
use crate::{
    Error, Result, adapter,
    model::{Binding, RegisteredRoot},
    reconcile::new_id,
};
use cap_std::fs::Dir;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

const TARGET: &str = "shared.md";

pub(crate) fn identity(dir: &Dir) -> Result<String> {
    let (device, file) = adapter::file_key(&dir.try_clone()?.into_std_file())?;
    Ok(format!("{device:016x}:{file:016x}"))
}

pub(crate) fn parent_id(root: &RegisteredRoot) -> Result<String> {
    Binding::manager_owned(root, TARGET)?;
    identity(&adapter::open_root(root)?)
}

/// Create one approved DSH summary. Never replace a pre-existing topic.
pub(crate) fn create_topic(
    root: &RegisteredRoot,
    parent: &str,
    topic: &str,
    output: &[u8],
) -> Result<()> {
    if root.harness() != crate::model::Harness::Dsh
        || !topic.starts_with("chm-codex-")
        || !topic.ends_with(".md")
        || !topic
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
    {
        return Err(Error::ProjectionDenied);
    }
    let dir = adapter::open_root(root)?;
    if identity(&dir)? != parent {
        return Err(Error::StaleBinding);
    }
    let name = format!(".chm-{}.tmp", new_id()?);
    let mut file = platform::create(&dir, &name)?;
    let key = adapter::file_key(&file)?;
    let result = (|| -> Result<()> {
        file.write_all(output)?;
        file.sync_all()?;
        drop(file);
        let actual = adapter::open_item(&dir, Path::new(&name))?;
        if adapter::multiple_links(&actual)?
            || adapter::file_key(&actual)? != key
            || identity(&adapter::open_root(root)?)? != parent
        {
            return Err(Error::UnsafePath);
        }
        drop(actual);
        platform::install(&dir, &name, topic, false).map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => Error::StaleVersion,
            _ => err.into(),
        })
    })();
    if result.is_err()
        && let Ok(file) = adapter::open_item(&dir, Path::new(&name))
        && adapter::file_key(&file).ok() == Some(key)
    {
        drop(file);
        let _ = dir.remove_file(&name);
    }
    result
}

fn checked_target(dir: &Dir, baseline: Option<&[u8]>) -> Result<Option<File>> {
    let mut file = match adapter::open_item(dir, Path::new(TARGET)) {
        Ok(file) => file,
        Err(Error::Missing) if baseline.is_none() => return Ok(None),
        Err(Error::Missing) => return Err(Error::StaleVersion),
        Err(e) => return Err(e),
    };
    if adapter::multiple_links(&file)?
        || !dir
            .entries()?
            .any(|entry| entry.is_ok_and(|e| e.file_name() == TARGET))
    {
        return Err(Error::UnsafePath);
    }
    let expected = baseline.ok_or(Error::StaleVersion)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes != expected {
        return Err(Error::StaleVersion);
    }
    Ok(Some(file))
}

pub(crate) fn publish(
    root: &RegisteredRoot,
    parent: &str,
    baseline: Option<&[u8]>,
    output: Option<&[u8]>,
) -> Result<()> {
    publish_with(root, parent, baseline, output, || {})
}

fn publish_with(
    root: &RegisteredRoot,
    parent: &str,
    baseline: Option<&[u8]>,
    output: Option<&[u8]>,
    after_stage: impl FnOnce(),
) -> Result<()> {
    Binding::manager_owned(root, TARGET)?;
    let dir = adapter::open_root(root)?;
    if identity(&dir)? != parent {
        return Err(Error::UnsafePath);
    }
    let current = checked_target(&dir, baseline)?;
    if output == baseline {
        return Ok(());
    }
    let recheck = || -> Result<()> {
        if parent_id(root)? != parent {
            return Err(Error::UnsafePath);
        }
        let latest = checked_target(&dir, baseline)?;
        if current.as_ref().map(adapter::file_key).transpose()?
            != latest.as_ref().map(adapter::file_key).transpose()?
        {
            return Err(Error::StaleVersion);
        }
        Ok(())
    };
    if let Some(bytes) = output {
        let name = format!(".chm-{}.tmp", new_id()?);
        let mut temp = platform::create(&dir, &name)?;
        let staged = (|| -> Result<()> {
            temp.write_all(bytes)?;
            temp.flush()?;
            temp.sync_all()?;
            after_stage();
            let actual = adapter::open_item(&dir, Path::new(&name))?;
            if adapter::multiple_links(&actual)?
                || adapter::file_key(&actual)? != adapter::file_key(&temp)?
            {
                return Err(Error::UnsafePath);
            }
            drop(actual);
            recheck()?;
            if let Some(target) = &current {
                platform::copy_permissions(target, &temp)?;
                temp.sync_all()?;
            }
            Ok(())
        })();
        let key = adapter::file_key(&temp)?;
        drop(temp);
        drop(current);
        let published = staged.and_then(|_| {
            platform::install(&dir, &name, TARGET, baseline.is_some()).map_err(|e| {
                if e.kind() == io::ErrorKind::AlreadyExists {
                    Error::StaleVersion
                } else {
                    e.into()
                }
            })
        });
        if let Err(e) = published {
            // Never unlink an unrelated file if the staging name was replaced.
            if let Ok(file) = adapter::open_item(&dir, Path::new(&name))
                && adapter::file_key(&file).ok() == Some(key)
            {
                drop(file);
                let _ = dir.remove_file(name);
            }
            return Err(e);
        }
    } else {
        // Undo of an exclusive creation. Absence is never a wildcard.
        recheck()?;
        drop(current);
        dir.remove_file(TARGET)?;
    }
    #[cfg(unix)]
    {
        // cap-std opens directory capabilities with O_PATH on Linux. Reopen
        // relative to that capability to obtain an fd supporting fsync.
        use rustix::fs::{Mode, OFlags, fsync, openat};
        let fd = openat(
            &dir,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(io::Error::from)?;
        fsync(fd).map_err(io::Error::from)?;
    }
    Ok(())
}

#[cfg(unix)]
mod platform {
    use super::*;
    use cap_std::fs::{OpenOptions, OpenOptionsExt};
    pub(super) fn copy_permissions(target: &File, temp: &File) -> Result<()> {
        use std::os::unix::fs::MetadataExt;
        let old = target.metadata()?;
        let new = temp.metadata()?;
        if old.uid() != new.uid() || old.gid() != new.gid() || old.mode() & 0o7000 != 0 {
            return Err(Error::UnsafePath);
        }
        temp.set_permissions(old.permissions())?;
        Ok(())
    }
    pub(super) fn create(dir: &Dir, name: &str) -> io::Result<File> {
        Ok(dir
            .open_with(
                name,
                OpenOptions::new().create_new(true).write(true).mode(0o600),
            )?
            .into_std())
    }
    pub(super) fn install(dir: &Dir, name: &str, target: &str, replace: bool) -> io::Result<()> {
        if replace {
            return dir.rename(name, dir, target);
        }
        #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
        {
            use rustix::fs::{RenameFlags, renameat_with};
            renameat_with(dir, name, dir, target, RenameFlags::NOREPLACE)?;
            Ok(())
        }
        #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
        {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle},
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, SECURITY_ATTRIBUTES,
            SetKernelObjectSecurity,
        },
        Storage::FileSystem::{
            CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ,
            GetFinalPathNameByHandleW, MOVEFILE_WRITE_THROUGH, MoveFileExW, ReplaceFileW,
            WRITE_DAC,
        },
    };

    // cap-std opens the directory without FILE_SHARE_DELETE, pinning the
    // parent. Resolve Win32 names from that handle, never from registry text.
    fn wide(dir: &Dir, name: &str) -> io::Result<Vec<u16>> {
        let mut path = vec![0u16; 32768];
        // SAFETY: valid open handle and a writable buffer of the specified size.
        let n = unsafe {
            GetFinalPathNameByHandleW(dir.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0)
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n >= path.len() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        path.truncate(n);
        if !path.ends_with(&[b'\\' as u16]) {
            path.push(b'\\' as u16);
        }
        path.extend(name.encode_utf16().chain([0]));
        Ok(path)
    }

    pub(super) fn create(dir: &Dir, name: &str) -> io::Result<File> {
        let path = wide(dir, name)?;
        // Protected DACL from creation: owner rights and LocalSystem only.
        let sddl: Vec<u16> = "D:P(A;;FA;;;OW)(A;;FA;;;SY)\0".encode_utf16().collect();
        let mut descriptor = null_mut();
        // SAFETY: terminated constant SDDL and a writable output pointer.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        // SAFETY: path is NUL-terminated, attributes retain the descriptor
        // through this call, and the exclusive child has no template handle.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_WRITE | WRITE_DAC,
                FILE_SHARE_READ,
                &attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        let result = if handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            // SAFETY: CreateFileW returned a unique owned handle.
            Ok(unsafe { File::from_raw_handle(handle) })
        };
        // SAFETY: the converter allocates this descriptor with LocalAlloc.
        unsafe {
            LocalFree(descriptor);
        }
        result
    }

    pub(super) fn dacl(file: &File) -> io::Result<Vec<u32>> {
        // A Windows ACL stores its length as a u16. Leave space for the
        // self-relative descriptor header and align the buffer to DWORD.
        let mut descriptor = vec![0u32; 16_400];
        let mut len = 0;
        // SAFETY: the file handle and the appropriately aligned output
        // buffer are live for this call. Size is in bytes.
        let ok = unsafe {
            GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                descriptor.as_mut_ptr().cast(),
                std::mem::size_of_val(descriptor.as_slice()) as u32,
                &mut len,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        descriptor.truncate((len as usize).div_ceil(4));
        Ok(descriptor)
    }

    pub(super) fn copy_permissions(target: &File, temp: &File) -> Result<()> {
        // ReplaceFileW alone can retain the protected staging descriptor
        // instead of the target's inherited DACL. Transfer via open handles.
        let mut descriptor = dacl(target)?;
        if dacl(temp)? == descriptor {
            return Ok(());
        }
        // SAFETY: descriptor was populated by GetKernelObjectSecurity above.
        let ok = unsafe {
            SetKernelObjectSecurity(
                temp.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                descriptor.as_mut_ptr().cast(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // Windows sets the automatic inheritance flag at publication. Check
        // every ACE and all other flags before the rename.
        let mut actual = dacl(temp)?;
        let inherited = u32::from(windows_sys::Win32::Security::SE_DACL_AUTO_INHERITED) << 16;
        actual[0] &= !inherited;
        descriptor[0] &= !inherited;
        if actual != descriptor {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }

    pub(super) fn install(dir: &Dir, name: &str, target: &str, replace: bool) -> io::Result<()> {
        let target = wide(dir, target)?;
        let temp = wide(dir, name)?;
        // SAFETY: both full names refer to direct children of the pinned
        // directory and remain NUL-terminated and live for the call.
        let ok = unsafe {
            if replace {
                // Require the original ACL merge to succeed. No delete-and-copy fallback.
                ReplaceFileW(target.as_ptr(), temp.as_ptr(), null(), 0, null(), null())
            } else {
                // No MOVEFILE_REPLACE_EXISTING, including if another creator won.
                MoveFileExW(temp.as_ptr(), target.as_ptr(), MOVEFILE_WRITE_THROUGH)
            }
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parent_id, publish, publish_with};
    use crate::{
        Error,
        model::{Harness, RegisteredRoot},
    };
    use std::fs;

    fn fixture() -> (tempfile::TempDir, RegisteredRoot) {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let dir = temp.path().join("项目");
        fs::create_dir(&dir).unwrap();
        let root = RegisteredRoot::new(Harness::Claude, "p", &dir).unwrap();
        (temp, root)
    }

    #[test]
    fn publish_and_undo_require_exact_owned_bytes() {
        let (_temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let file = root.path().join("shared.md");
        publish(&root, &parent, None, Some(b"A\r\n")).unwrap();
        assert!(publish(&root, &parent, None, Some(b"bad")).is_err());
        assert!(publish(&root, &parent, Some(b"A\n"), Some(b"bad")).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"A\r\n");
        publish(&root, &parent, Some(b"A\r\n"), Some(b"B")).unwrap();
        assert!(publish(&root, &parent, Some(b"A\r\n"), None).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"B");
        publish(&root, &parent, Some(b"B"), None).unwrap();
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn fail_closed_on_root_replacement_or_unmanaged_harness() {
        let (temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let other = RegisteredRoot::new(Harness::Dsh, "p", root.path()).unwrap();
        assert!(publish(&other, &parent, None, Some(b"A")).is_err());
        fs::rename(root.path(), temp.path().join("original")).unwrap();
        fs::create_dir(root.path()).unwrap();
        assert!(publish(&root, &parent, None, Some(b"A")).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn recheck_editor_change_after_staging_and_clean_up() {
        let (_temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let file = root.path().join("shared.md");
        for initial in [None, Some(&b"A"[..])] {
            if let Some(bytes) = initial {
                fs::write(&file, bytes).unwrap();
            }
            let result = publish_with(&root, &parent, initial, Some(b"B"), || {
                fs::write(&file, b"C").unwrap()
            });
            assert!(matches!(result, Err(Error::StaleVersion)));
            assert_eq!(fs::read(&file).unwrap(), b"C");
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn do_not_replace_or_unlink_an_aliased_file() {
        let (temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let other = temp.path().join("outside.md");
        let file = root.path().join("shared.md");
        fs::write(&other, b"A").unwrap();
        fs::hard_link(&other, &file).unwrap();
        for output in [None, Some(&b"B"[..])] {
            assert!(matches!(
                publish(&root, &parent, Some(b"A"), output),
                Err(Error::UnsafePath)
            ));
            assert_eq!(fs::read(&file).unwrap(), b"A");
            assert_eq!(fs::read(&other).unwrap(), b"A");
        }
    }

    #[cfg(windows)]
    #[test]
    fn staged_descriptor_is_private_and_published_file_keeps_its_dacl() {
        let dacl =
            |path: &std::path::Path| super::platform::dacl(&fs::File::open(path).unwrap()).unwrap();
        let (_temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let file = root.path().join("shared.md");
        fs::write(&file, b"A").unwrap();
        let original = dacl(&file);
        publish_with(&root, &parent, Some(b"A"), Some(b"B"), || {
            let staged = fs::read_dir(root.path())
                .unwrap()
                .map(|f| f.unwrap().path())
                .find(|p| p.extension().is_some_and(|e| e == "tmp"))
                .unwrap();
            let staged_dacl = dacl(&staged);
            // SECURITY_DESCRIPTOR_RELATIVE starts with two bytes followed by Control.
            assert_ne!(
                staged_dacl[0] >> 16 & u32::from(windows_sys::Win32::Security::SE_DACL_PROTECTED),
                0
            );
        })
        .unwrap();
        let published = dacl(&file);
        assert_eq!(original[0], published[0]);
        assert!(original == published);
    }

    #[cfg(windows)]
    #[test]
    fn busy_target_leaves_original_and_no_temporary_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let file = root.path().join("shared.md");
        fs::write(&file, b"A").unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        assert!(publish(&root, &parent, Some(b"A"), Some(b"B")).is_err());
        drop(lock);
        assert_eq!(fs::read(&file).unwrap(), b"A");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn new_file_is_private_and_replacement_preserves_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (_temp, root) = fixture();
        let parent = parent_id(&root).unwrap();
        let file = root.path().join("shared.md");
        publish(&root, &parent, None, Some(b"A")).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        publish(&root, &parent, Some(b"A"), Some(b"B")).unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
}
