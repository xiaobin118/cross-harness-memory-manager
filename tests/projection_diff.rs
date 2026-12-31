mod common;
use common::Fixture;
use serde_json::Value;
use std::{fs, process::Command};

fn plan(existing: bool) -> (Fixture, String) {
    let f = Fixture::new();
    f.register("dsh");
    let target = f.register("claude");
    f.replace("dsh/topic.md", b"orchard revision\r\n");
    let scan = f.run(&["scan", "--project", "demo"]);
    if existing {
        f.replace("claude/shared.md", b"previous\n");
    }
    let id = scan["items"][0]["memory_id"].as_str().unwrap();
    let bind = f.run(&[
        "projection",
        "bind",
        id,
        "--root",
        &target,
        "--path",
        "shared.md",
    ]);
    let view = f.run(&[
        "projection",
        "plan",
        bind["binding"]["binding_id"].as_str().unwrap(),
    ]);
    (f, view["plan"]["plan_id"].as_str().unwrap().into())
}

fn denied(f: &Fixture, id: &str, reason: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args([
            "--state-dir",
            "state",
            "--json",
            "memory",
            "projection",
            "diff",
            id,
        ])
        .output()
        .unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"],
        reason
    );
}

#[test]
fn preview_is_read_only_and_undo_shows_the_exact_backup() {
    let (f, id) = plan(true);
    let initial = f.run(&["audit"]);
    let diff = f.run(&["projection", "diff", &id]);
    assert_eq!(diff["diff"]["before"], "previous\n");
    assert_eq!(diff["diff"]["after"], "orchard revision\r\n");
    assert_eq!(diff["diff"]["plan"]["plan_id"], id);
    assert_eq!(f.run(&["audit"]), initial);
    f.expect_bytes("claude/shared.md", b"previous\n");
    let op = f.run(&["apply", &id]);
    denied(&f, &id, "stale-version");
    let undo = f.run(&["undo", op["receipt"]["operation_id"].as_str().unwrap()]);
    let reverse = f.run(&[
        "projection",
        "diff",
        undo["plan"]["plan_id"].as_str().unwrap(),
    ]);
    assert_eq!(reverse["diff"]["after"], "previous\n");
    assert_eq!(reverse["diff"]["before"], "orchard revision\r\n");
}
#[test]
fn changed_target_never_enters_a_diff_or_gets_overwritten() {
    let (f, id) = plan(false);
    let diff = f.run(&["projection", "diff", &id]);
    assert!(diff["diff"]["before"].is_null());
    assert!(!f.dir().join("claude/shared.md").exists());
    fs::write(f.dir().join("claude/shared.md"), "unreviewed").unwrap();
    denied(&f, &id, "stale-version");
    f.expect_bytes("claude/shared.md", b"unreviewed");
}
#[test]
fn ambiguous_source_cannot_be_exported_through_the_diff() {
    let (f, id) = plan(false);
    f.run(&["projection", "diff", &id]);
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
    denied(&f, &id, "projection-denied");
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args([
            "--state-dir",
            "state",
            "--json",
            "memory",
            "apply",
            &id,
            "--require-exportable",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success() && out.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&out.stderr).unwrap()["error"],
        "projection-denied"
    );
    assert!(!f.dir().join("claude/shared.md").exists());
}
#[test]
fn reviewed_apply_is_idempotent_and_can_be_undone() {
    let (f, id) = plan(false);
    let apply = ["apply", &id, "--require-exportable"];
    let op = f.run(&apply);
    assert_eq!(op, f.run(&apply));
    let undo = f.run(&["undo", op["receipt"]["operation_id"].as_str().unwrap()]);
    let reverse = undo["plan"]["plan_id"].as_str().unwrap();
    f.run(&["projection", "diff", reverse]);
    f.run(&["apply", reverse, "--require-exportable"]);
    assert!(!f.dir().join("claude/shared.md").exists());
}
