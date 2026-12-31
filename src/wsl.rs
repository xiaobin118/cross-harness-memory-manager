//! Windows transport only. Linux CHM owns the database, adapters and keyring.
use crate::wsl_path::distribution;
use clap::Args;
use std::{
    ffi::OsString,
    io::Write,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

#[derive(Args)]
pub struct Wsl {
    /// Exact WSL distribution name (see wsl.exe --list --quiet).
    #[arg(short = 'd', long, value_parser = distribution)]
    distribution: String,
    /// Trusted Linux executable. Defaults to ~/.local/bin/chm for the distro's default user.
    #[arg(long, value_parser = absolute)]
    cli: Option<String>,
    /// Override cwd, HOME and the three harness locations for an isolated test.
    #[arg(long, value_parser = absolute, requires = "cli")]
    home: Option<String>,
    /// Unmodified arguments for Linux CHM, including any nested -- separator.
    #[arg(last = true, required = true, value_name = "CHM_ARGS")]
    args: Vec<String>,
}

fn absolute(path: &str) -> Result<String, &'static str> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| part == "..")
    {
        return Err("use an absolute Linux path");
    }
    Ok(path.to_string())
}

// Never search PATH or the project directory for the Windows launcher.
fn launcher() -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    // SAFETY: the API receives the writable array and its capacity in UTF-16 units.
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    (n > 0 && n < path.len())
        .then(|| PathBuf::from(OsString::from_wide(&path[..n])).join("wsl.exe"))
}

impl Wsl {
    fn command(&self, exe: PathBuf, flags: &[&str]) -> Command {
        let mut cmd = Command::new(exe);
        cmd.env_remove("WSLENV");
        cmd.args([
            "--distribution",
            &self.distribution,
            "--cd",
            if self.home.is_some() { "/" } else { "~" },
            "--exec",
            "/usr/bin/env",
        ]);
        if let Some(home) = &self.home {
            cmd.args([
                format!("--chdir={home}"),
                format!("HOME={home}"),
                format!("DSH_HOME={home}/.dsh"),
                format!("CLAUDE_CONFIG_DIR={home}/.claude"),
                format!("CODEX_HOME={home}/.codex"),
            ]);
        }
        // No shell, PATH lookup, project-controlled executable or command string.
        cmd.arg(self.cli.as_deref().unwrap_or("./.local/bin/chm"))
            .args(flags)
            .args(&self.args);
        cmd
    }

    pub fn run(&self, flags: &[&str]) -> ExitCode {
        let json = flags.contains(&"--json")
            || self
                .args
                .iter()
                .take_while(|s| *s != "--")
                .any(|s| s == "--json" || s == "--format=json");
        let fail = |code: &str| {
            if json {
                crate::json_error(code);
            } else {
                eprintln!("{code}: check the distribution and its Linux CHM installation");
            }
            ExitCode::FAILURE
        };
        // A Windows drive or UNC path is a relative name inside Linux.
        // Do not create an unrelated state directory with that literal name.
        let mut args = flags
            .iter()
            .copied()
            .chain(self.args.iter().map(String::as_str))
            .take_while(|arg| *arg != "--");
        while let Some(arg) = args.next() {
            let state = if arg == "--state-dir" {
                args.next()
            } else {
                arg.strip_prefix("--state-dir=")
            };
            if state.is_some_and(|value| absolute(value).is_err()) {
                return fail("wsl-invalid-path");
            }
        }
        let Some(exe) = launcher() else {
            return fail("wsl-unavailable");
        };
        let mut cmd = self.command(exe, flags);
        // Inherit binary stdin. WSL itself sends localized UTF-16 launch errors
        // to stdout. Keep them out of one-shot JSON replies, but never buffer
        // a long-running watch or evidence service.
        let capture = json && !self.args.iter().any(|s| s == "watch" || s == "serve");
        if capture {
            cmd.stdout(Stdio::piped());
        }
        if json {
            cmd.stderr(Stdio::piped());
        }
        let Ok(out) = cmd.spawn().and_then(|child| child.wait_with_output()) else {
            return fail("wsl-unavailable");
        };
        if capture
            && out.status.success()
            && std::io::stdout().lock().write_all(&out.stdout).is_err()
        {
            return ExitCode::FAILURE;
        }
        if !out.status.success() && json {
            // WSL may prepend UTF-16 network warnings to Linux's UTF-8 stderr.
            // Return only a CHM error, never a mixed stream or a raw Windows path.
            let error =
                out.stderr.iter().rposition(|&b| b == b'{').and_then(|i| {
                    serde_json::from_slice::<serde_json::Value>(&out.stderr[i..]).ok()
                });
            if let Some(code) = error
                .as_ref()
                .filter(|v| v["schema_version"] == 1)
                .and_then(|v| v["error"].as_str())
            {
                crate::json_error(code);
            } else if matches!(out.status.code(), Some(126 | 127)) {
                return fail("wsl-cli-unavailable");
            } else {
                return fail("wsl-unavailable");
            }
        }
        ExitCode::from(
            out.status
                .code()
                .and_then(|x| x.try_into().ok())
                .unwrap_or(1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_does_not_evaluate_search_text_or_consume_separators() {
        let target = Wsl {
            distribution: "Ubuntu-24.04".into(),
            cli: None,
            home: None,
            args: vec![
                "memory".into(),
                "search".into(),
                "--".into(),
                "$(whoami) & 中文".into(),
            ],
        };
        let cmd = target.command("placeholder".into(), &["--json"]);
        let args: Vec<_> = cmd.get_args().map(|x| x.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "--distribution",
                "Ubuntu-24.04",
                "--cd",
                "~",
                "--exec",
                "/usr/bin/env",
                "./.local/bin/chm",
                "--json",
                "memory",
                "search",
                "--",
                "$(whoami) & 中文"
            ]
        );
    }
}
