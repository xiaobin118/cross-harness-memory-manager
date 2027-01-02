use chm::{
    adapter,
    model::{Binding, Harness, RegisteredRoot, ResourceRole},
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

#[test]
fn native_claude_opt_in_adds_read_only_sources_and_preserves_shared_identity() {
    let temp = tempfile::tempdir().unwrap();
    let dir = dunce::canonicalize(temp.path()).unwrap();
    let memory = dir.join("memory");
    let state = dir.join("state");
    fs::create_dir_all(memory.join("nested")).unwrap();
    let topic = "---\nname: note\ntype: feedback\n---\norchard use tests";
    for (name, text) in [
        ("MEMORY.md", "[rules](反馈.md)"),
        ("反馈.md", topic),
        ("shared.md", "shared"),
        (".hidden.md", "hidden"),
        ("nested/skip.md", "nested"),
        ("draft.txt", "draft"),
    ] {
        fs::write(memory.join(name), text).unwrap();
    }
    let cli = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(&dir)
            .arg("--state-dir")
            .arg(&state)
            .args(["--json", "memory"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    let mut args = vec![
        "root",
        "add",
        "--project",
        "test",
        "--path",
        "memory",
        "--harness",
        "claude",
    ];
    let id = cli(&args)["root"]["id"].clone();
    let old = cli(&["scan"]);
    assert_eq!(old["items"].as_array().unwrap().len(), 1);
    args.push("--claude-native");
    let upgraded = cli(&args);
    assert_eq!(upgraded["root"]["id"], id);
    assert_eq!(upgraded["root"]["claude_native"], true);
    args.pop();
    assert_eq!(cli(&args), upgraded);
    assert_eq!(cli(&["root", "list"])["roots"].as_array().unwrap().len(), 1);
    let scanned = cli(&["scan"]);
    let items = scanned["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(
        items
            .iter()
            .filter(|row| row["action"] == "created")
            .count(),
        2
    );
    let entries = cli(&["load-status", "--project", "test", "--file-names"]);
    assert!(
        entries["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["source_id"] == old["items"][0]["source_id"] && e["version"] == 1)
    );
    fs::write(
        state.join("recall.json"),
        json!({"schema_version":1,"projects":[{"cwd":dir,"project":"test"}]}).to_string(),
    )
    .unwrap();
    let recall = || cli(&["recall", "--cwd", ".", "--query", "orchard"]);
    let index = cli(&["recall", "--cwd", ".", "--query", "rules"]);
    assert_eq!(index["items"][0]["body"], "[rules](反馈.md)");
    let first = recall();
    assert_eq!(first["items"][0]["body"], topic);
    assert_eq!(first["items"][0]["harness"], "claude");
    fs::write(memory.join("反馈.md"), "orchard new content").unwrap();
    cli(&["scan"]);
    let next = recall();
    assert_eq!(next["items"][0]["version"], 2);
    assert_eq!(
        next["items"][0]["memory_id"],
        first["items"][0]["memory_id"]
    );
    let root = &chm::registry::list(&state).unwrap().roots[0];
    for (name, role) in [
        ("MEMORY.md", ResourceRole::ClaudeIndex),
        ("反馈.md", ResourceRole::ClaudeTopic),
    ] {
        assert_eq!(adapter::classify(root, Path::new(name)), Some(role));
        assert!(Binding::manager_owned(root, name).is_err());
    }
    for path in [
        ".hidden.md",
        "../outside.md",
        "nested/skip.md",
        "draft.txt",
        "/root.md",
        "Shared.md",
    ] {
        assert!(adapter::classify(root, Path::new(path)).is_none());
    }
    assert!(
        RegisteredRoot::new(Harness::Dsh, "test", &memory)
            .unwrap()
            .with_claude_native()
            .is_err()
    );
}

#[test]
fn claude_types_require_unambiguous_top_level_frontmatter() {
    for kind in ["feedback", "user", "project", "reference"] {
        let text =
            format!("\u{feff}---\r\ndescription: example\r\ntype: \"{kind}\"\r\n---\r\nother");
        assert_eq!(adapter::claude_memory_type(&text), Some(kind));
    }
    for text in [
        "type: project",
        "---\ntype: project",
        "---\ntype: foreign\n---",
        "---\ntype: feedback\ntype: user\n---",
        "---\nnotes: |\n  type: user\n---",
    ] {
        assert_eq!(adapter::claude_memory_type(text), None);
    }
}
