use chm::adapter::{discover, read, render};
use chm::model::{Access, Binding, CanonicalRevision, Harness, RegisteredRoot, ResourceRole};
use std::{fs, path::Path, process::Command};

fn tempdir() -> std::io::Result<tempfile::TempDir> {
    // On macOS the OS temp path can start with the /var symlink.
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir())?)
}

const TOPIC: &[u8] = include_bytes!("fixtures/dsh/caching.md");

fn root(dir: &Path, harness: Harness, project: &str) -> RegisteredRoot {
    RegisteredRoot::new(harness, project, dir).unwrap()
}

#[test]
fn edits_change_fingerprint_but_identity_belongs_to_project_root_and_topic() {
    let temp = tempdir().unwrap();
    let a = temp.path().join("a");
    let b = temp.path().join("b");
    for dir in [&a, &b] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("caching.md"), TOPIC).unwrap();
    }
    let scan = |dir: &Path, project| {
        let items = discover(&root(dir, Harness::Dsh, project)).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].access(), Access::ReadOnly);
        read(&items[0]).unwrap()
    };
    let before = scan(&a, "one");
    let other = scan(&b, "two");
    assert_eq!(before.fingerprint, other.fingerprint);
    assert_ne!(before.source_id, other.source_id);
    assert_ne!(before.source_id, scan(&a, "two").source_id);
    assert_ne!(before.source_id, scan(&b, "one").source_id);

    fs::write(a.join("caching.md"), b"# New policy\n").unwrap();
    let after = scan(&a, "one");
    assert_eq!(before.source_id, after.source_id);
    assert_ne!(before.fingerprint, after.fingerprint);
    assert_eq!(after.bytes, b"# New policy\n");
}

#[test]
fn same_root_and_bytes_do_not_merge_harnesses_or_distinct_topics() {
    let dir = tempdir().unwrap();
    for name in ["shared.md", "topic.md"] {
        fs::write(dir.path().join(name), TOPIC).unwrap();
    }
    let dsh = discover(&root(dir.path(), Harness::Dsh, "demo")).unwrap();
    let claude = discover(&root(dir.path(), Harness::Claude, "demo")).unwrap();
    assert_eq!(dsh[0].path(), claude[0].path());
    assert_ne!(dsh[0].source_id(), claude[0].source_id());
    assert_ne!(dsh[0].source_id(), dsh[1].source_id());
    assert_eq!(claude[1].access(), Access::InventoryOnly);
}

#[test]
fn snapshot_debug_redacts_paths_labels_content_and_fingerprint() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("ROOT-CANARY");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("TOPIC-CANARY.md"),
        b"# TITLE-CANARY\r\nBODY-CANARY",
    )
    .unwrap();
    let root = root(&dir, Harness::Dsh, "PROJECT-CANARY");
    let item = discover(&root).unwrap().remove(0);
    let snapshot = read(&item).unwrap();

    for value in [
        &root as &dyn std::fmt::Debug,
        &item,
        &snapshot,
        &snapshot.evidence,
    ] {
        for text in [format!("{value:?}"), format!("{value:#?}")] {
            assert!(!text.contains("CANARY"));
            // Derived Debug prints raw bytes as decimal lists, including in pretty mode.
            let compact: String = text.split_whitespace().collect();
            for bytes in [snapshot.bytes.as_slice(), snapshot.fingerprint.as_slice()] {
                let sequence = bytes
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                assert!(!compact.contains(&sequence));
            }
        }
    }
}

#[test]
fn snapshot_evidence_survives_replacement_and_distinguishes_artifacts() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("rollout_summaries")).unwrap();
    for (harness, name, role) in [
        (Harness::Dsh, "构建.md", ResourceRole::DshTopic),
        (Harness::Claude, "shared.md", ResourceRole::ClaudeShared),
        (Harness::Codex, "MEMORY.md", ResourceRole::CodexHandbook),
        (
            Harness::Codex,
            "raw_memories.md",
            ResourceRole::CodexAggregate,
        ),
        (
            Harness::Codex,
            "memory_summary.md",
            ResourceRole::CodexSummary,
        ),
        (
            Harness::Codex,
            "rollout_summaries/demo.md",
            ResourceRole::CodexRolloutSummary,
        ),
    ] {
        let root = root(dir, harness, "demo");
        let path = dir.join(name);
        fs::write(&path, b"# First\r\nA").unwrap();
        let capture = || {
            let items = discover(&root).unwrap();
            read(
                items
                    .iter()
                    .find(|item| item.path() == Path::new(name))
                    .unwrap(),
            )
            .unwrap()
        };
        let first = capture();
        fs::write(dir.join("saving.tmp"), b"# Other\r\nB").unwrap();
        fs::rename(dir.join("saving.tmp"), &path).unwrap();
        let second = capture();
        assert_eq!(first.bytes, b"# First\r\nA");
        assert_eq!(second.bytes, b"# Other\r\nB");
        assert_ne!(first.fingerprint, second.fingerprint);
        assert_eq!(first.source_id, second.source_id);
        assert_eq!(first.evidence, second.evidence);
        assert_eq!(first.evidence.root_id, root.id());
        assert_eq!(first.evidence.relative_path, Path::new(name));
        assert_eq!(first.evidence.harness, harness);
        assert_eq!(first.evidence.rule_version, 1);
        assert_eq!(first.evidence.role, role);
    }
}

#[test]
fn rename_preserves_chinese_path_and_raw_crlf() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("项目");
    fs::create_dir(&dir).unwrap();
    let root = root(&dir, Harness::Dsh, "示例");
    let path = dir.join("构建.md");
    fs::write(&path, TOPIC).unwrap();
    let first = discover(&root).unwrap().remove(0);
    let replacement = dir.join("saving.tmp");
    let bytes = "# 构建\r\n第二行\r\n".as_bytes();
    fs::write(&replacement, bytes).unwrap();
    fs::rename(replacement, path).unwrap();
    let second = discover(&root).unwrap().remove(0);
    assert_eq!(first.source_id(), second.source_id());
    assert_eq!(read(&first).unwrap().bytes, bytes);
    assert_eq!(read(&second).unwrap().bytes, bytes);
    let previous = read(&second).unwrap();
    fs::write(dir.join("tmp"), vec![b'a'; bytes.len()]).unwrap();
    fs::rename(dir.join("tmp"), dir.join("构建.md")).unwrap();
    let current = read(&second).unwrap();
    assert_eq!(previous.source_id, current.source_id);
    assert_ne!(previous.fingerprint, current.fingerprint);
}

#[test]
fn reserved_and_unknown_files_are_inventory_only_and_aliases_deduplicate() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    for name in [
        "MEMORY.md",
        "2026-12-29.md",
        "profile.md",
        "opaque.db",
        ".saving.md",
    ] {
        fs::write(dir.join(name), TOPIC).unwrap();
    }
    fs::write(dir.join("topic.md"), TOPIC).unwrap();
    fs::hard_link(dir.join("topic.md"), dir.join("z.md")).unwrap();
    let items = discover(&root(dir, Harness::Dsh, "demo")).unwrap();
    assert_eq!(items.len(), 6);
    for item in items {
        if item.path() == Path::new("topic.md") {
            assert_eq!(read(&item).unwrap().bytes, TOPIC);
        } else {
            assert_eq!(item.access(), Access::InventoryOnly);
            assert_eq!(read(&item).unwrap_err().code(), "inventory-only");
        }
    }
}

#[test]
fn missing_item_and_unavailable_root_are_distinct() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("memory");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("topic.md"), TOPIC).unwrap();
    let root = root(&dir, Harness::Dsh, "demo");
    let item = discover(&root).unwrap().remove(0);
    fs::remove_file(dir.join("topic.md")).unwrap();
    assert_eq!(read(&item).unwrap_err().code(), "item-missing");
    assert!(discover(&root).unwrap().is_empty());
    fs::remove_dir(dir).unwrap();
    assert_eq!(discover(&root).unwrap_err().code(), "root-unavailable");
    assert_eq!(read(&item).unwrap_err().code(), "root-unavailable");
}

#[test]
fn reject_outside_link_even_when_parent_changes_after_discovery() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("memory");
    let nested = dir.join("rollout_summaries");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::create_dir(outside.join("child")).unwrap();
    fs::write(nested.join("demo.md"), TOPIC).unwrap();
    fs::write(outside.join("demo.md"), b"outside").unwrap();
    let root = root(&dir, Harness::Codex, "demo");
    let item = discover(&root).unwrap().remove(0);
    fs::rename(&nested, temp.path().join("old")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &nested).unwrap();
    #[cfg(windows)]
    {
        let status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "New-Item -ItemType Junction -Path $env:LINK -Target $env:OUTSIDE -ErrorAction Stop | Out-Null"])
            .env("LINK", &nested).env("OUTSIDE", &outside).status().unwrap();
        assert!(status.success());
    }
    assert_eq!(read(&item).unwrap_err().code(), "unsafe-path");
    assert_eq!(discover(&root).unwrap_err().code(), "unsafe-path");
    assert_eq!(
        RegisteredRoot::new(Harness::Dsh, "demo", &nested)
            .unwrap_err()
            .code(),
        "unsafe-path"
    );
    assert_eq!(
        RegisteredRoot::new(Harness::Dsh, "demo", &nested.join("child"))
            .unwrap_err()
            .code(),
        "unsafe-path"
    );
}

#[test]
fn codex_artifacts_are_separate_read_only_files() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("rollout_summaries")).unwrap();
    let fixtures: [(&str, &[u8]); 4] = [
        ("MEMORY.md", include_bytes!("fixtures/codex/MEMORY.md")),
        (
            "raw_memories.md",
            include_bytes!("fixtures/codex/raw_memories.md"),
        ),
        (
            "memory_summary.md",
            include_bytes!("fixtures/codex/memory_summary.md"),
        ),
        (
            "rollout_summaries/demo.md",
            include_bytes!("fixtures/codex/rollout_summaries/demo.md"),
        ),
    ];
    for (name, body) in fixtures {
        fs::write(dir.join(name), body).unwrap();
    }
    let root = root(dir, Harness::Codex, "demo");
    let items = discover(&root).unwrap();
    assert_eq!(items.len(), 4);
    for (name, body) in fixtures {
        let item = items.iter().find(|i| i.path() == Path::new(name)).unwrap();
        assert_eq!(item.access(), Access::ReadOnly);
        assert_eq!(read(item).unwrap().bytes, body);
    }
    assert!(Binding::manager_owned(&root, "shared.md").is_err());
}

#[test]
fn only_an_explicit_claude_binding_can_render_without_writing() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    let fixture = include_bytes!("fixtures/claude/shared.md");
    fs::write(dir.join("shared.md"), fixture).unwrap();
    let root = root(dir, Harness::Claude, "demo");
    let item = discover(&root).unwrap().remove(0);
    assert_eq!(read(&item).unwrap().bytes, fixture);
    assert_eq!(item.access(), Access::ReadOnly);
    for path in ["MEMORY.md", "../shared.md", "other.md"] {
        assert!(Binding::manager_owned(&root, path).is_err());
    }
    let binding = Binding::manager_owned(&root, "shared.md").unwrap();
    let revision = CanonicalRevision {
        bytes: b"next\r\n".to_vec(),
    };
    assert_eq!(render(&revision, &binding).unwrap().bytes, revision.bytes);
    assert_eq!(fs::read(dir.join("shared.md")).unwrap(), fixture);
}

#[test]
fn cli_persists_idempotent_roots_in_isolated_state() {
    let temp = tempdir().unwrap();
    let state = temp.path().join("state");
    let cli = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .args(args)
            .arg("--state-dir")
            .arg(&state)
            .arg("--json")
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.stderr);
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(value["schema_version"], 1);
        value
    };
    for project in ["a", "a", "b"] {
        let path = temp.path().join(project);
        fs::create_dir_all(&path).unwrap();
        let add = cli(&[
            "memory",
            "root",
            "add",
            "--harness",
            "dsh",
            "--project",
            project,
            "--path",
            path.to_str().unwrap(),
        ]);
        assert!(add["root"]["id"].is_string());
    }
    let list = cli(&["memory", "root", "list"]);
    let roots = list["roots"].as_array().unwrap();
    assert_eq!(roots.len(), 2);
    assert_ne!(roots[0]["id"], roots[1]["id"]);
    assert_eq!(roots[0]["project"], "a");
}

#[test]
fn corrupted_root_identity_cannot_alias_another_project() {
    let temp = tempdir().unwrap();
    let state = temp.path().join("state");
    let dir = temp.path().join("memory");
    fs::create_dir(&dir).unwrap();
    chm::registry::add(&state, root(&dir, Harness::Dsh, "a")).unwrap();
    let registry = state.join("roots.json");
    let mut data: serde_json::Value =
        serde_json::from_slice(&fs::read(&registry).unwrap()).unwrap();
    data["roots"][0]["project"] = "b".into();
    fs::write(&registry, data.to_string()).unwrap();
    assert!(chm::registry::list(&state).is_err());
    if let Ok(forged) = serde_json::from_value::<RegisteredRoot>(data["roots"][0].clone()) {
        assert!(discover(&forged).is_err());
        assert!(chm::registry::add(&state.join("second"), forged).is_err());
    }
}

#[test]
fn case_alias_does_not_bypass_claude_inventory_policy() {
    let temp = tempdir().unwrap();
    fs::write(temp.path().join("SHARED.md"), TOPIC).unwrap();
    let root = root(temp.path(), Harness::Claude, "demo");
    assert_eq!(discover(&root).unwrap()[0].access(), Access::InventoryOnly);
    let binding = Binding::manager_owned(&root, "shared.md").unwrap();
    let revision = CanonicalRevision {
        bytes: TOPIC.to_vec(),
    };
    let result = render(&revision, &binding);
    assert_eq!(result.is_err(), temp.path().join("shared.md").exists());
}

#[test]
fn json_argument_errors_use_the_same_schema() {
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .args(["--json", "memory", "root", "add"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["schema_version"], 1);
    assert_eq!(error["error"], "invalid-arguments");
}

#[test]
fn replacement_must_not_follow_a_file_symlink() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("memory");
    fs::create_dir(&dir).unwrap();
    let outside = temp.path().join("outside");
    fs::write(&outside, b"outside").unwrap();
    let path = dir.join("topic.md");
    fs::write(&path, TOPIC).unwrap();
    let root = root(&dir, Harness::Dsh, "demo");
    let item = discover(&root).unwrap().remove(0);
    fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    #[cfg(windows)]
    match std::os::windows::fs::symlink_file(&outside, &path) {
        // Without Developer Mode Windows may restrict file symlinks to admins.
        Err(e) if e.raw_os_error() == Some(1314) => {
            eprintln!("file symlink privilege unavailable, directory junction covered separately");
            return;
        }
        result => result.unwrap(),
    }
    assert_eq!(read(&item).unwrap_err().code(), "unsafe-path");
    assert_eq!(discover(&root).unwrap_err().code(), "unsafe-path");
}
