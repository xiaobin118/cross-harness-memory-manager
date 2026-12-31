//! Shared by the Windows sidecar and native directory picker.
//! State selections use the Linux CLI. Source selections use Windows file access.
use std::path::Path;

pub fn distribution(name: &str) -> Result<String, &'static str> {
    if name.is_empty()
        || name.starts_with(['-', '.'])
        || name.trim() != name
        || name.contains(['/', '\\', ':', '"'])
        || name.chars().any(char::is_control)
    {
        return Err("wsl-invalid-path");
    }
    Ok(name.to_string())
}

pub fn selection(dir: &Path) -> Result<Option<(String, String)>, &'static str> {
    let text = dir.to_str().ok_or("invalid-input")?.replace('/', "\\");
    let Some(unc) = text.strip_prefix(r"\\") else {
        return Ok(None);
    };
    let unc = if unc
        .get(..6)
        .is_some_and(|s| s.eq_ignore_ascii_case("?\\UNC\\"))
    {
        &unc[6..]
    } else {
        unc
    };
    let mut parts = unc.trim_end_matches('\\').split('\\');
    let server = parts.next().unwrap_or_default();
    if !(server.eq_ignore_ascii_case("wsl.localhost") || server.eq_ignore_ascii_case("wsl$")) {
        return Ok(None);
    }
    let distro = distribution(parts.next().unwrap_or_default())?;
    let mut path = String::new();
    for component in parts {
        if matches!(component, "" | "." | "..") || component.chars().any(char::is_control) {
            return Err("wsl-invalid-path");
        }
        path.push('/');
        path.push_str(component);
    }
    if path.is_empty() {
        return Err("wsl-invalid-path");
    }
    Ok(Some((distro, path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_translate_complete_wsl_unc_paths() {
        for path in [
            r"\\wsl.localhost\Ubuntu-24.04\home\果 园\.chm",
            r"\\WSL$\Ubuntu-24.04\home\果 园\.chm\",
            r"\\?\UNC\wsl.localhost\Ubuntu-24.04\home\果 园\.chm",
        ] {
            assert_eq!(
                selection(Path::new(path)).unwrap(),
                Some(("Ubuntu-24.04".into(), "/home/果 园/.chm".into()))
            );
        }
        for path in [
            r"C:\state",
            r"\\wsl.localhost.example\share\dir",
            r"\\server\Ubuntu\foo",
        ] {
            assert!(selection(Path::new(path)).unwrap().is_none());
        }
        for path in [
            r"\\wsl$\Ubuntu",
            r"\\wsl.localhost\--help\dir",
            r"\\wsl$\Ubuntu\home\..\root",
            r"\\wsl$\Ubuntu\\bad",
        ] {
            assert_eq!(selection(Path::new(path)), Err("wsl-invalid-path"));
        }
    }
}
