//! Windows owns the SQLite store, keyring, readers and version history. WSL
//! supplies only a distribution name, the guest home and file sharing.
use crate::{Error, Result, wsl_path};
use std::{
    ffi::OsString,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub fn launcher() -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    // SAFETY: the API receives the writable array and its capacity in UTF-16 units.
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    (n > 0 && n < path.len())
        .then(|| PathBuf::from(OsString::from_wide(&path[..n])).join("wsl.exe"))
}

fn output(args: &[&str]) -> Result<Vec<u8>> {
    let result = Command::new(launcher().ok_or(Error::WslUnavailable)?)
        .env_remove("WSLENV")
        .creation_flags(0x08000000)
        .args(args)
        .output()
        .map_err(|_| Error::WslUnavailable)?;
    if !result.status.success() || result.stdout.len() > 65536 {
        return Err(Error::WslUnavailable);
    }
    Ok(result.stdout)
}

fn parse_list(raw: &[u8]) -> Result<Vec<String>> {
    let text = if raw.contains(&0) || raw.starts_with(&[0xff, 0xfe]) {
        if !raw.len().is_multiple_of(2) {
            return Err(Error::WslUnavailable);
        }
        let units = raw
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&units).map_err(|_| Error::WslUnavailable)?
    } else {
        String::from_utf8(raw.to_vec()).map_err(|_| Error::WslUnavailable)?
    };
    Ok(text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|s| wsl_path::distribution(s).ok())
        .filter(|s| !matches!(s.as_str(), "docker-desktop" | "docker-desktop-data"))
        .collect())
}

pub fn distributions() -> Result<Vec<String>> {
    parse_list(&output(&["--list", "--quiet"])?)
}

pub(crate) struct Guest {
    name: String,
    pub home: PathBuf,
}

fn share(name: &str, linux: &str) -> Result<PathBuf> {
    let mut path = PathBuf::from(format!(r"\\wsl.localhost\{name}\"));
    let text = linux.strip_suffix('/').unwrap_or(linux);
    let tail = text.strip_prefix('/').ok_or(Error::InvalidInput)?;
    for part in tail.split('/') {
        if matches!(part, "" | "." | "..")
            || part.ends_with([' ', '.'])
            || part.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            || part.chars().any(char::is_control)
        {
            return Err(Error::InvalidInput);
        }
        path.push(part);
    }
    Ok(path)
}

impl Guest {
    pub fn resolve(name: &str, home: Option<&str>) -> Result<Self> {
        wsl_path::distribution(name).map_err(|_| Error::InvalidInput)?;
        if !distributions()?.iter().any(|n| n == name) {
            return Err(Error::WslUnavailable);
        }
        let path = if let Some(path) = home {
            share(name, path)?
        } else {
            let bytes = output(&[
                "--distribution",
                name,
                "--cd",
                "~",
                "--exec",
                "/bin/pwd",
                "-P",
            ])?;
            let home = std::str::from_utf8(&bytes).map_err(|_| Error::WslUnavailable)?;
            share(name, home.trim_end_matches(['\r', '\n']))?
        };
        if !crate::model::check_components(&path)? || !path.is_dir() {
            return Err(Error::RootUnavailable);
        }
        Ok(Self {
            name: name.into(),
            home: path,
        })
    }

    pub fn resolve_path(&self, value: &Path) -> Result<PathBuf> {
        let s = value.to_str().ok_or(Error::InvalidInput)?;
        if let Some((name, linux)) = wsl_path::selection(value).map_err(|_| Error::InvalidInput)? {
            if self.name != name {
                return Err(Error::ScopeMismatch);
            }
            return share(&name, &linux);
        }
        if s == "~" || s == "~/" {
            return Ok(self.home.clone());
        }
        if let Some(rest) = s.strip_prefix("~/") {
            let (_, home) = wsl_path::selection(&self.home)
                .ok()
                .flatten()
                .ok_or(Error::InvalidInput)?;
            return share(&self.name, &format!("{home}/{rest}"));
        }
        share(&self.name, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_guest_paths_and_names() {
        let bytes: Vec<_> = "\u{feff}Ubuntu\r\ndocker-desktop\r\n工作\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(parse_list(&bytes).unwrap(), ["Ubuntu", "工作"]);
        let guest = Guest {
            name: "Ubuntu".into(),
            home: share("Ubuntu", "/home/test").unwrap(),
        };
        for p in [
            "C:/work",
            r"\\server\share\work",
            r"\\wsl$\Debian\home",
            "/a/../b",
            "~/../x",
            "/a//b",
            "/this:stream",
            "relative",
        ] {
            assert!(guest.resolve_path(Path::new(p)).is_err(), "{p}");
        }
        for p in [
            "~/果 园",
            "/home/test/果 园",
            r"\\wsl$\Ubuntu\home\test\果 园",
        ] {
            assert_eq!(
                guest.resolve_path(Path::new(p)).unwrap(),
                Path::new(r"\\wsl.localhost\Ubuntu\home\test\果 园")
            );
        }
    }
}
