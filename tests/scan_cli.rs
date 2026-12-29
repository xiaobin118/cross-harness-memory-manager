use chm::{
    model::{Harness, RegisteredRoot},
    registry,
};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn run(dir: &Path, args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(dir)
        .args(["--state-dir", "state", "--json", "memory"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["schema_version"], 1);
    result
}

fn add_project(dir: &Path, project: &str) {
    let root = dir.join(project);
    fs::create_dir(&root).unwrap();
    fs::write(root.join("缓存.md"), "initialvalue\r\n").unwrap();
    run(
        dir,
        &[
            "root",
            "add",
            "--project",
            project,
            "--harness",
            "dsh",
            "--path",
            project,
        ],
    );
}

#[test]
fn scan_tracks_renamed_saves_across_processes_and_refreshes_the_index() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    add_project(dir, "demo");
    let cli = |args: &[&str]| run(dir, args);
    let first = cli(&["scan"]);
    let original = &first["items"][0];
    let id = original["memory_id"].as_str().unwrap();
    assert!(original["source_id"].is_string());
    assert_eq!(original["version"], 1);
    assert!(original["action"].is_string());
    let staged = dir.join("demo/edit.tmp");
    fs::write(&staged, "updatedvalue\n").unwrap();
    fs::rename(staged, dir.join("demo/缓存.md")).unwrap();
    let second = cli(&["scan"]);
    let edited = &second["items"][0];
    assert_eq!(edited["source_id"], original["source_id"]);
    assert_eq!(edited["memory_id"], id);
    assert_eq!(edited["version"], 2);
    cli(&["scan"]);
    let summary = cli(&["show", id])["memory"].clone();
    assert_eq!(summary["memory_id"], id);
    assert_eq!(summary["version"], 2);
    assert!(summary["scope"].is_string());
    assert_eq!(summary["indexed"], true);
    assert!(!summary.to_string().contains("updatedvalue"));
    let search = |query| cli(&["search", query, "--project", "demo"])["memories"].clone();
    assert_eq!(search("initialvalue"), serde_json::json!([]));
    assert_eq!(search("updatedvalue"), serde_json::json!([summary]));
    assert_eq!(cli(&["list"])["memories"], search("updatedvalue"));
}

#[test]
fn identical_topics_remain_separate_in_scoped_listing_and_search() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    for project in ["one", "two"] {
        add_project(dir, project);
    }
    let first = run(dir, &["scan"]);
    let items = first["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_ne!(items[0]["source_id"], items[1]["source_id"]);
    assert_ne!(items[0]["memory_id"], items[1]["memory_id"]);
    let scoped = |project| {
        let list = run(dir, &["list", "--project", project]);
        let hits = run(dir, &["search", "initialvalue", "--project", project]);
        assert_eq!(list["memories"], hits["memories"]);
        assert_eq!(list["memories"].as_array().unwrap().len(), 1);
        list["memories"][0].clone()
    };
    let one = scoped("one");
    let two = scoped("two");
    assert_ne!(one["scope"], two["scope"]);
    assert_ne!(one["memory_id"], two["memory_id"]);
}

#[test]
fn project_scan_does_not_import_other_registered_roots() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    add_project(dir, "one");
    add_project(dir, "two");
    let result = run(dir, &["scan", "--project", "two"]);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        run(dir, &["list", "--project", "one"])["memories"],
        serde_json::json!([])
    );
    let two = run(dir, &["list", "--project", "two"]);
    assert_eq!(
        two["memories"][0]["memory_id"],
        result["items"][0]["memory_id"]
    );
}

#[test]
fn reject_state_inside_registered_root_before_opening_the_database() {
    for root in [".", "state"] {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let dir = temp.path();
        fs::create_dir(dir.join("state")).unwrap();
        run(
            dir,
            &[
                "root",
                "add",
                "--project",
                "demo",
                "--harness",
                "dsh",
                "--path",
                root,
            ],
        );
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(dir)
            .args(["--state-dir", "state", "--json", "memory", "scan"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        let result: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(result["error"], "invalid-input");
        assert!(!dir.join("state/memory.sqlite3").exists());
    }
}

#[test]
fn codex_artifacts_cannot_be_registered_as_ordinary_topics_in_either_order() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    let codex = dir.join("codex");
    let summaries = codex.join("rollout_summaries");
    fs::create_dir_all(&summaries).unwrap();
    let protected = RegisteredRoot::new(Harness::Codex, "one", &codex).unwrap();
    for path in [&codex, &summaries] {
        for harness in [Harness::Dsh, Harness::Claude] {
            let ordinary = RegisteredRoot::new(harness, "two", path).unwrap();
            for (a, b) in [(&ordinary, &protected), (&protected, &ordinary)] {
                let state = tempfile::tempdir_in(dir).unwrap();
                registry::add(state.path(), a.clone()).unwrap();
                let err = registry::add(state.path(), b.clone()).unwrap_err();
                assert_eq!(err.code(), "scope-mismatch");
                assert_eq!(registry::list(state.path()).unwrap().roots, vec![a.clone()]);
            }
        }
    }

    let state = dir.join("state");
    registry::add(&state, protected).unwrap();
    let unrelated = codex.join("rollout_summaries_extra");
    fs::create_dir(&unrelated).unwrap();
    for project in ["one", "two"] {
        let root = RegisteredRoot::new(Harness::Dsh, project, &unrelated).unwrap();
        registry::add(&state, root).unwrap();
    }
    assert_eq!(registry::list(&state).unwrap().roots.len(), 3);
}

#[test]
fn reject_preexisting_codex_overlap_before_project_filter_can_hide_it() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    let root = dir.join("shared");
    let state = dir.join("state");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&state).unwrap();
    fs::write(root.join("raw_memories.md"), "fixtureonly").unwrap();
    let roots = [
        RegisteredRoot::new(Harness::Dsh, "one", &root).unwrap(),
        RegisteredRoot::new(Harness::Codex, "two", &root).unwrap(),
    ];
    let old = serde_json::json!({"schema_version":1, "roots":roots});
    fs::write(state.join("roots.json"), old.to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(dir)
        .args([
            "--state-dir",
            "state",
            "--json",
            "memory",
            "scan",
            "--project",
            "one",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let result: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(result["error"], "scope-mismatch");
    assert!(!state.join("memory.sqlite3").exists());
    assert!(!state.join("vault").exists());
}
