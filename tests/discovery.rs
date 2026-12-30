mod common;
use serde_json::Value;
use std::{fs, path::Path, process::Command};
use std::{io::Write, process::Stdio};

struct Lab(tempfile::TempDir);

impl Lab {
    fn new() -> Self {
        let lab =
            Self(tempfile::tempdir_in(dunce::canonicalize(std::env::temp_dir()).unwrap()).unwrap());
        lab.file("工作区/甲/.dsh/memory/topic.md", "orchard BODY_MARKER");
        lab.file("工作区/乙/.dsh/memory/topic.md", "orchard BODY_MARKER");
        lab.file(
            "home/.claude/projects/one/memory/shared.md",
            "claude BODY_MARKER",
        );
        lab.file(
            "home/.claude/projects/two/memory/MEMORY.md",
            "index BODY_MARKER",
        );
        lab.file(
            "home/.codex/memories/rollout_summaries/test.md",
            "sealed BODY_MARKER",
        );
        lab.file("home/.dsh/memory/profile.md", "profile BODY_MARKER");
        lab
    }
    fn dir(&self) -> &Path {
        self.0.path()
    }
    fn file(&self, name: &str, body: &str) {
        let file = self.dir().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, body).unwrap();
    }
    fn cli(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_chm"));
        let home = self.dir().join("home");
        cmd.current_dir(self.dir())
            .env("HOME", &home)
            .env("USERPROFILE", home)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("DSH_HOME")
            .env("ANTHROPIC_API_KEY", "BODY_MARKER")
            .args(["--json", "--state-dir", "state", "memory"]);
        cmd
    }
    fn discover(&self) -> Value {
        ok(self.cli().args(["discover", "--workspace", "工作区"]))
    }
    fn manage(&self, id: &str) -> Command {
        let mut cmd = self.cli();
        cmd.args([
            "agent",
            "manage",
            "--workspace",
            "工作区",
            "--project",
            "demo",
            "--accept",
            id,
        ]);
        cmd
    }
}

fn ok(cmd: &mut Command) -> Value {
    let output = cmd.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("BODY_MARKER"));
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["schema_version"], 1);
    data
}

fn error(cmd: &mut Command, code: &str) {
    let output = cmd.output().unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let data: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(data["error"], code);
}

fn candidates(data: &Value) -> &[Value] {
    data["discovery"]["candidates"].as_array().unwrap()
}

fn find<'a>(data: &'a Value, path: &str) -> &'a Value {
    candidates(data)
        .iter()
        .find(|c| Path::new(c["path"].as_str().unwrap()).ends_with(path))
        .unwrap()
}

#[test]
fn environment_inventory_is_stable_scoped_and_creates_no_state() {
    let lab = Lab::new();
    lab.file("工作区/.git/no/.dsh/memory/topic.md", "BODY_MARKER");
    lab.file("工作区/node_modules/no/.dsh/memory/topic.md", "BODY_MARKER");
    let report = lab.discover();
    assert_eq!(candidates(&report).len(), 6);
    assert_eq!(
        report,
        ok(lab.cli().args([
            "discover",
            "--workspace",
            "工作区",
            "--workspace",
            "工作区/甲"
        ]))
    );
    assert_eq!(find(&report, "one/memory")["supported"], 1);
    assert_eq!(find(&report, "two/memory")["inventory_only"], 1);
    assert_eq!(find(&report, ".codex/memories")["access"], "sealed");
    assert_eq!(
        find(&report, "home/.dsh/memory")["access"],
        "inventory-only"
    );
    assert_ne!(
        find(&report, "甲/.dsh/memory")["id"],
        find(&report, "乙/.dsh/memory")["id"]
    );
    assert!(!report.to_string().contains("topic.md"));
    assert!(!lab.dir().join("state").exists());
}

#[test]
fn active_overrides_replace_defaults_and_missing_or_bad_paths_are_isolated() {
    let lab = Lab::new();
    lab.file("alt/projects/x/memory/shared.md", "BODY_MARKER");
    lab.file("alt/memories/MEMORY.md", "BODY_MARKER");
    let alt = lab.dir().join("alt");
    let view = ok(lab
        .cli()
        .current_dir(lab.dir().join("工作区/甲"))
        .env("CLAUDE_CONFIG_DIR", &alt)
        .env("CODEX_HOME", &alt)
        .env("DSH_HOME", "relative")
        .args(["discover", "--files"]));
    assert_eq!(candidates(&view).len(), 3);
    assert_eq!(find(&view, "alt/memories")["supported"], 1);
    assert_eq!(find(&view, "x/memory")["files"][0]["path"], "shared.md");
    assert_eq!(find(&view, "甲/.dsh/memory")["harness"], "dsh");
    assert!(!view["discovery"]["warnings"].as_array().unwrap().is_empty());
    assert!(!lab.dir().join("state").exists());
}

#[test]
fn agent_only_enrolls_approved_roots_and_refreshes_without_publishing() {
    let lab = Lab::new();
    let report = lab.discover();
    let id = find(&report, "甲/.dsh/memory")["id"].as_str().unwrap();
    let second = find(&report, "one/memory")["id"].as_str().unwrap();
    let out = ok(lab.manage(id).args(["--accept", second]));
    let work = &out["management"];
    assert_eq!(work["roots"].as_array().unwrap().len(), 2);
    assert_eq!(work["items"].as_array().unwrap().len(), 2);
    assert_eq!(work["items"][0]["version"], 1);
    assert_eq!(work["items"][0]["next"], "review-context");
    assert!(!work.to_string().contains(".dsh"));
    lab.file(
        "工作区/甲/.dsh/memory/topic.md",
        "orchard BODY_MARKER updated",
    );
    let update = ok(lab.cli().args(["agent", "manage", "--project", "demo"]));
    assert!(
        update["management"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["version"] == 2)
    );
    ok(&mut lab.manage(id));
    assert_eq!(
        ok(lab.cli().args(["root", "list"]))["roots"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        fs::read_to_string(lab.dir().join("home/.claude/projects/one/memory/shared.md")).unwrap(),
        "claude BODY_MARKER"
    );
    error(
        lab.cli().args([
            "agent",
            "manage",
            "--project",
            "other",
            "--workspace",
            "工作区",
            "--accept",
            id,
        ]),
        "scope-mismatch",
    );
}

#[test]
fn stale_or_unapproved_selection_never_partially_enrolls() {
    let lab = Lab::new();
    let report = lab.discover();
    let id = find(&report, "乙/.dsh/memory")["id"].as_str().unwrap();
    let first = find(&report, "甲/.dsh/memory")["id"].as_str().unwrap();
    let path = lab.dir().join("工作区/乙/.dsh/memory");
    fs::rename(&path, path.with_file_name("old")).unwrap();
    lab.file("工作区/乙/.dsh/memory/topic.md", "swapped BODY_MARKER");
    error(lab.manage(first).args(["--accept", id]), "stale-version");
    error(
        &mut lab.manage(find(&report, "home/.dsh/memory")["id"].as_str().unwrap()),
        "inventory-only",
    );
    error(
        lab.cli().args(["agent", "manage", "--project", "demo"]),
        "root-unavailable",
    );
    assert!(!lab.dir().join("state").exists());
}

#[test]
fn linked_projects_are_skipped_without_hiding_siblings() {
    let lab = Lab::new();
    lab.file("outside/.dsh/memory/private.md", "BODY_MARKER");
    let link = lab.dir().join("工作区/jump");
    let outside = lab.dir().join("outside");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    #[cfg(windows)]
    assert!(Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command",
            "New-Item -ItemType Junction -Path $env:LINK -Target $env:OUTSIDE -ErrorAction Stop | Out-Null"])
        .env("LINK", &link).env("OUTSIDE", &outside).status().unwrap().success());
    let inventory = ok(lab.cli().args([
        "discover",
        "--files",
        "--workspace",
        "工作区",
        "--workspace",
        "工作区/jump",
    ]));
    assert_eq!(candidates(&inventory).len(), 6);
    assert!(!inventory.to_string().contains("private.md"));
    assert!(
        inventory["discovery"]["warnings"]
            .to_string()
            .contains("unsafe-path")
    );
}

#[test]
fn custom_claude_location_and_depth_are_explicit() {
    let lab = Lab::new();
    lab.file("custom a/shared.md", "BODY_MARKER");
    let data = ok(lab.cli().args([
        "discover",
        "--workspace",
        "工作区",
        "--depth",
        "0",
        "--claude-memory",
        "custom a",
    ]));
    assert_eq!(candidates(&data).len(), 5);
    let custom = find(&data, "custom a");
    assert_eq!(custom["origin"], "claude-custom");
    error(
        &mut lab.manage(custom["id"].as_str().unwrap()),
        "stale-version",
    );
    error(
        lab.cli().args(["discover", "--depth", "9"]),
        "invalid-arguments",
    );
    assert!(!lab.dir().join("state").exists());
}

#[test]
fn sealed_sources_require_a_key_and_never_offer_export() {
    let lab = Lab::new();
    let report = lab.discover();
    let id = find(&report, ".codex/memories")["id"].as_str().unwrap();
    error(&mut lab.manage(id), "key-unavailable");
    assert!(!lab.dir().join("state").exists());
    let mut child = lab
        .manage(id)
        .arg("--key-stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&[42; 32]).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let data: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(data["management"]["items"][0]["next"], "keep-private");
    assert!(!data.to_string().contains("BODY_MARKER"));
}

#[test]
fn duplicate_advice_preserves_assigned_ids_and_never_merges() {
    let lab = Lab::new();
    lab.file("工作区/甲/.dsh/memory/copy.md", "orchard BODY_MARKER");
    let report = lab.discover();
    let id = find(&report, "甲/.dsh/memory")["id"].as_str().unwrap();
    let data = ok(&mut lab.manage(id));
    let items = data["management"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|i| i["next"] == "review-duplicates" && i["version"] == 1)
    );
    assert_eq!(items[0]["duplicate_ids"][0], items[1]["memory_id"]);
    assert_eq!(
        ok(lab.cli().args(["list", "--project", "demo"]))["memories"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn no_state_files_inside_a_candidate_even_on_first_use() {
    let lab = Lab::new();
    let report = lab.discover();
    let id = find(&report, "甲/.dsh/memory")["id"].as_str().unwrap();
    let mut cmd = lab.cli();
    cmd.current_dir(lab.dir().join("工作区/甲/.dsh/memory"))
        .args([
            "agent",
            "manage",
            "--project",
            "demo",
            "--accept",
            id,
            "--workspace",
        ])
        .arg(lab.dir().join("工作区"));
    error(&mut cmd, "invalid-input");
    assert!(!lab.dir().join("工作区/甲/.dsh/memory/state").exists());
}

#[test]
fn custom_overrides_cannot_relabel_protected_directories() {
    let lab = Lab::new();
    let view = ok(lab.cli().args([
        "discover",
        "--claude-memory",
        "home/.codex/memories",
        "--claude-memory",
        "home/.codex/memories/rollout_summaries",
        "--claude-memory",
        "home/.dsh/memory",
        "--workspace",
        "missing",
    ]));
    assert_eq!(candidates(&view).len(), 4);
    let warnings = view["discovery"]["warnings"].to_string();
    assert!(warnings.contains("scope-mismatch"));
    assert!(warnings.contains("root-unavailable"));
}

#[test]
fn changed_environment_and_duplicate_ids_fail_closed() {
    let lab = Lab::new();
    let report = lab.discover();
    let id = find(&report, "one/memory")["id"].as_str().unwrap();
    error(
        lab.manage(id)
            .env("CLAUDE_CONFIG_DIR", lab.dir().join("new")),
        "stale-version",
    );
    error(lab.manage(id).args(["--accept", id]), "invalid-input");
    assert!(!lab.dir().join("state").exists());
}

#[test]
fn refresh_leaves_authorized_targets_and_open_conflicts_for_review() {
    let lab = common::Fixture::new();
    lab.register("dsh");
    let target = lab.register("claude");
    let manage = ["agent", "manage", "--project", "demo"];
    lab.replace("dsh/topic.md", b"baseline");
    let report = lab.run(&manage);
    let id = report["management"]["items"][0]["memory_id"]
        .as_str()
        .unwrap();
    let binding = lab.run(&[
        "projection",
        "bind",
        id,
        "--root",
        &target,
        "--path",
        "shared.md",
    ]);
    let plan = lab.run(&[
        "projection",
        "plan",
        binding["binding"]["binding_id"].as_str().unwrap(),
    ]);
    lab.run(&["apply", plan["plan"]["plan_id"].as_str().unwrap()]);
    lab.run(&manage);
    lab.replace("dsh/topic.md", b"plugin revision");
    lab.run(&manage);
    lab.expect_bytes("claude/shared.md", b"baseline");
    lab.replace("claude/shared.md", b"independent edit");
    let conflict = lab.run(&manage);
    assert_eq!(
        conflict["management"]["items"][0]["next"],
        "review-conflict"
    );
    assert_eq!(
        lab.run(&["conflicts", "list"])["conflicts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    lab.expect_bytes("dsh/topic.md", b"plugin revision");
    lab.expect_bytes("claude/shared.md", b"independent edit");
}
