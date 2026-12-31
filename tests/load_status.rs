mod common;
use common::Fixture;
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const STATUS: &[&str] = &["load-status", "--project", "demo"];

#[test]
fn desktop_labels_are_opt_in_and_never_name_restricted_files() {
    let f = Fixture::new();
    f.register("dsh");
    f.register("codex");
    f.replace("dsh/发布说明.md", b"ordinary label fixture");
    f.replace("codex/MEMORY.md", b"private-marker");
    let mut scan = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args([
            "--state-dir",
            "state",
            "--json",
            "--key-stdin",
            "memory",
            "scan",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    scan.stdin.take().unwrap().write_all(&[17; 32]).unwrap();
    assert!(scan.wait().unwrap().success());
    let plain = f.run(STATUS);
    assert!(!plain.to_string().contains("发布说明"));
    let view = f.run(&["load-status", "--project", "demo", "--file-names"]);
    let rows = view["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let labels: Vec<_> = rows
        .iter()
        .filter_map(|row| row["file_name"].as_str())
        .collect();
    assert_eq!(labels, ["发布说明.md"]);
    for marker in ["ordinary label fixture", "private-marker", "MEMORY.md"] {
        assert!(!view.to_string().contains(marker));
    }
}

#[test]
fn bounded_evidence_and_key_stdin_are_separate() {
    use chm::store::LoadEvidence;
    let mut padded = br#"{"schema_version":1,"observations":[]}"#.to_vec();
    padded.resize(65537, b' ');
    assert!(LoadEvidence::read(&padded[..]).is_err());
    let f = Fixture::new();
    let result = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args(["--json", "--key-stdin", "memory"])
        .args(STATUS)
        .arg("--evidence-stdin")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(!f.dir().join(".chm").exists());
}

#[test]
fn ambiguous_roots_cannot_receive_session_credit() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard-marker");
    f.run(&["scan"]);
    let event = event(&f.run(STATUS)["items"][0], "session-loaded");
    f.run(&[
        "root",
        "add",
        "--harness",
        "dsh",
        "--project",
        "other",
        "--path",
        "dsh",
    ]);
    assert_eq!(f.run(STATUS)["items"][0]["accepts_evidence"], false);
    observe(&f, &[event], false);
}

fn observe(f: &Fixture, events: &[Value], success: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args(["--state-dir", "state", "--json", "memory"])
        .args(STATUS)
        .arg("--evidence-stdin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let line = json!({"schema_version":1,"observations":events}).to_string();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.success(), success);
    if !success {
        assert!(out.stdout.is_empty());
    }
    let view: Value =
        serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap();
    for marker in [
        "orchard-marker",
        "shared.md",
        "topic.md",
        "blob_ref",
        "plaintext_hash",
        "private-marker",
    ] {
        assert!(!view.to_string().contains(marker));
    }
    view
}

fn event(item: &Value, kind: &str) -> Value {
    json!({"kind":kind,"memory_id":item["memory_id"],"source_id":item["source_id"],
    "binding_position":item["binding_position"],"version":item["version"]})
}

fn endpoint(f: &Fixture, id: &str) -> Value {
    f.run(STATUS)["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source_id"] == id)
        .unwrap()
        .clone()
}

#[test]
fn confirmed_publication_never_implies_session_or_tool_and_undo_invalidates_reports() {
    let f = Fixture::new();
    f.register("dsh");
    let root = f.register("claude");
    f.replace("dsh/topic.md", b"orchard-marker\r\n");
    let scan = f.run(&["scan"]);
    let memory = scan["items"][0]["memory_id"].as_str().unwrap();
    let bind = f.run(&[
        "projection",
        "bind",
        memory,
        "--root",
        &root,
        "--path",
        "shared.md",
    ]);
    let id = bind["binding"]["binding_id"].as_str().unwrap();
    let preview = f.run(&["projection", "plan", id]);
    assert_eq!(endpoint(&f, id)["file_published"], "unknown");
    let apply = f.run(&["apply", preview["plan"]["plan_id"].as_str().unwrap()]);
    f.run(&["scan"]);
    let item = endpoint(&f, id);
    assert_eq!(item["file_published"], "confirmed");
    assert_eq!(item["session_loaded"], "unknown");
    assert_eq!(item["tool_read"], "unknown");
    let read = event(&item, "tool-read");
    let status = observe(&f, std::slice::from_ref(&read), true);
    let target = status["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source_id"] == id)
        .unwrap();
    assert_eq!(target["tool_read"], "reported");
    assert_eq!(target["session_loaded"], "unknown");
    assert_eq!(endpoint(&f, id), item);
    let undo = f.run(&["undo", apply["receipt"]["operation_id"].as_str().unwrap()]);
    f.run(&["apply", undo["plan"]["plan_id"].as_str().unwrap()]);
    assert_eq!(endpoint(&f, id)["file_published"], "unknown");
    observe(&f, &[read], false);
}

#[test]
fn observations_are_temporary_scoped_and_reject_stale_or_invalid_batches() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard-marker");
    f.run(&["scan"]);
    let before = f.run(STATUS);
    assert_eq!(
        f.run(&["load-status", "--project", "other"])["items"],
        json!([])
    );
    let item = &before["items"][0];
    let load = event(item, "session-loaded");
    let read = event(item, "tool-read");
    let loaded = observe(&f, std::slice::from_ref(&load), true);
    assert_eq!(loaded["items"][0]["session_loaded"], "reported");
    assert_eq!(loaded["items"][0]["tool_read"], "unknown");
    let both = observe(&f, &[load.clone(), read.clone()], true);
    assert_eq!(both["items"][0]["tool_read"], "reported");
    assert_eq!(both["items"][0]["session_loaded"], "reported");
    assert_eq!(both["items"][0]["file_published"], "unknown");
    for (key, value) in [
        ("kind", json!("attempt")),
        ("body", json!("private-marker")),
        ("source_id", json!("private-marker")),
        ("memory_id", json!("private-marker")),
        ("version", json!(2)),
        ("binding_position", json!(9999)),
    ] {
        let mut invalid = read.clone();
        invalid[key] = value;
        observe(&f, &[load.clone(), invalid], false);
    }
    assert_eq!(f.run(STATUS), before);
    f.replace("dsh/topic.md", b"updated");
    f.run(&["scan"]);
    observe(&f, &[read], false);
    assert_eq!(f.run(STATUS)["items"][0]["session_loaded"], "unknown");
}
