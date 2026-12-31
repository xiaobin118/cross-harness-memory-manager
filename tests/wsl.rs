use std::process::Command;

#[test]
fn refusing_a_missing_desktop_state_never_creates_it() {
    let temp = tempfile::tempdir().unwrap();
    let state = temp.path().join("vanished");
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .arg("--state-dir")
        .arg(&state)
        .args([
            "--require-existing-state",
            "--json",
            "memory",
            "root",
            "list",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"], "root-unavailable");
    assert!(!state.exists());
}

#[cfg(windows)]
#[test]
fn never_open_a_wsl_share_as_a_windows_database() {
    for state in [
        r"\\wsl.localhost\fake-distro\state",
        r"\\?\UNC\WSL$\fake-distro\state",
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .args(["--state-dir", state, "--json", "memory", "root", "list"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"], "wsl-invalid-path");
    }
}

#[cfg(windows)]
#[test]
fn reject_invalid_wsl_launch_options_before_starting_a_distribution() {
    for options in [
        vec!["--distribution", "--help"],
        vec!["--distribution", "Ubuntu/.."],
        vec!["--distribution", "Ubuntu", "--cli", r"C:\chm.exe"],
        vec![
            "--distribution",
            "Ubuntu",
            "--home",
            "relative",
            "--cli",
            "/bin/chm",
        ],
        vec!["--distribution", "Ubuntu", "--home", "/tmp/test"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .arg("wsl")
            .args(options)
            .args(["--", "--json", "memory", "root", "list"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["error"], "invalid-arguments");
        assert!(out.stdout.is_empty());
    }
}
