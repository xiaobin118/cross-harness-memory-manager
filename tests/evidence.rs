mod common;

use common::Fixture;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Seek, Write},
    process::Command,
};

const SESSION: &str = "opaque-session-canary";
const LIST: &[&str] = &["evidence", "list", "--project", "demo"];

fn fixture(harness: &str) -> Fixture {
    let f = Fixture::new();
    f.register(harness);
    f.replace(&format!("{harness}/shared.md"), b"body-canary");
    f.run(&["scan"]);
    f
}

fn report(f: &Fixture, project: &str) -> Value {
    let status = f.run(&["load-status", "--project", project]);
    let item = &status["items"][0];
    assert_eq!(item["accepts_evidence"], true);
    json!({
        "schema_version":1,"producer":"dsh-headless","session_id":SESSION,
        "observations":[{"memory_id":item["memory_id"],"source_id":item["source_id"],
            "version":item["version"],"binding_position":item["binding_position"],
            "kind":"session-loaded"}]
    })
}

// Separate processes and real stdin. Oversized input must not block on a pipe
// if argument validation fails before the CLI starts reading.
fn send(f: &Fixture, args: &[&str], input: &str, success: bool) -> Value {
    let mut stdin = tempfile::tempfile_in(f.dir()).unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    stdin.rewind().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args(["--state-dir", "state", "--json", "memory"])
        .args(args)
        .stdin(stdin)
        .output()
        .unwrap();
    for channel in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(channel);
        for marker in [SESSION, "body-canary", "shared.md", "private-marker"] {
            assert!(!text.contains(marker));
        }
    }
    assert_eq!(out.status.success(), success, "{args:?}");
    if !success {
        assert!(out.stdout.is_empty());
    }
    let reply: Value =
        serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap();
    assert_eq!(reply["schema_version"], 1);
    reply
}

fn record(f: &Fixture, project: &str, input: &Value, success: bool) -> Value {
    send(
        f,
        &["evidence", "record", "--project", project],
        &input.to_string(),
        success,
    )["receipt"]
        .clone()
}

#[test]
fn identical_session_ids_and_forgetting_are_project_scoped() {
    let f = fixture("dsh");
    fs::create_dir(f.dir().join("other")).unwrap();
    f.replace("other/shared.md", b"body-canary");
    f.run(&[
        "root",
        "add",
        "--project",
        "other",
        "--path",
        "other",
        "--harness",
        "dsh",
    ]);
    f.run(&["scan"]);
    let input = report(&f, "demo");
    let demo = record(&f, "demo", &input, true);
    record(&f, "other", &input, false);
    let other = record(&f, "other", &report(&f, "other"), true);
    let id = demo["session_ref"].as_str().unwrap();
    assert_ne!(demo["session_ref"], other["session_ref"]);
    let foreign = f.run(&["evidence", "list", "--project", "other", "--session", id]);
    assert_eq!(foreign["items"], json!([]));
    let forget = |project| f.run(&["evidence", "forget", "--project", project, "--session", id]);
    assert_eq!(forget("other")["receipt"]["deleted"], 0);
    assert_eq!(forget("demo")["receipt"]["deleted"], 1);
    assert_eq!(forget("demo")["receipt"]["deleted"], 0);
    assert_eq!(f.run(LIST)["items"], json!([]));
    let status = |p| f.run(&["load-status", "--project", p])["items"][0]["session_loaded"].clone();
    assert_eq!(status("demo"), "unknown");
    assert_eq!(status("other"), "reported");
}

#[test]
fn invalid_reports_are_rejected_atomically_without_echoing_input() {
    let f = fixture("claude");
    let mut input = report(&f, "demo");
    record(&f, "demo", &input, false); // DSH producer cannot identify a Claude endpoint.
    input["producer"] = json!("external");
    for (field, value) in [
        ("schema_version", json!(2)),
        ("session_id", json!(" ")),
        ("session_id", json!("a\nb")),
        ("session_id", json!("s".repeat(129))),
        ("extra", json!("private-marker")),
        ("producer", json!("private-marker")),
        ("observations", json!([])),
    ] {
        let mut invalid = input.clone();
        invalid[field] = value;
        record(&f, "demo", &invalid, false);
    }
    let mut mixed = input.clone();
    let mut stale = input["observations"][0].clone();
    stale["binding_position"] = json!(9999);
    mixed["observations"].as_array_mut().unwrap().push(stale);
    record(&f, "demo", &mixed, false);
    let args = ["evidence", "record", "--project", "demo"];
    let mut padded = input.to_string();
    padded.push_str(&" ".repeat(65537 - padded.len()));
    send(&f, &args, &padded, false);
    send(
        &f,
        &["evidence", "record", "--project", "demo", "--key-stdin"],
        &input.to_string(),
        false,
    );
    assert_eq!(f.run(LIST)["items"], json!([]));
    assert_eq!(record(&f, "demo", &input, true)["inserted"], 1);
}

#[test]
fn one_shot_load_status_remains_ephemeral() {
    let f = fixture("dsh");
    let input = report(&f, "demo");
    let once = json!({"schema_version":1,"observations":input["observations"]});
    let view = send(
        &f,
        &["load-status", "--project", "demo", "--evidence-stdin"],
        &once.to_string(),
        true,
    );
    assert_eq!(view["items"][0]["session_loaded"], "reported");
    assert_eq!(f.run(LIST)["items"], json!([]));
}

#[test]
fn expiry_hides_rows_before_purging_and_a_retry_does_not_extend_retention() {
    let f = fixture("dsh");
    let input = report(&f, "demo");
    record(&f, "demo", &input, true);
    let db = Connection::open(f.dir().join("state/memory.sqlite3")).unwrap();
    let age = |seconds: i64| {
        db.execute(
            "UPDATE load_evidence SET recorded_at=unixepoch()-?1",
            [seconds],
        )
        .unwrap();
    };
    age(60);
    let before = f.run(LIST);
    assert_eq!(record(&f, "demo", &input, true)["inserted"], 0);
    assert_eq!(f.run(LIST), before);
    age(30 * 86400);
    assert_eq!(f.run(LIST)["items"], json!([]));
    let view = f.run(&["load-status", "--project", "demo"]);
    assert_eq!(view["items"][0]["recorded_sessions"], 0);
    assert_eq!(view["items"][0]["session_loaded"], "unknown");
    let purge = |project| {
        f.run(&["evidence", "purge-expired", "--project", project])["receipt"]["deleted"].clone()
    };
    assert_eq!(purge("other"), 0);
    assert_eq!(purge("demo"), 1);
    assert_eq!(purge("demo"), 0);
    record(&f, "demo", &input, true);
    age(31 * 86400);
    let mut next = input;
    next["session_id"] = json!("new-session");
    record(&f, "demo", &next, true);
    assert_eq!(purge("demo"), 0);
}

#[test]
fn full_project_still_allows_retries_and_rejects_overflow_without_eviction() {
    let f = fixture("dsh");
    let mut input = report(&f, "demo");
    record(&f, "demo", &input, true);
    let db = Connection::open(f.dir().join("state/memory.sqlite3")).unwrap();
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<4095)
         INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,version,binding_position,kind)
         SELECT scope,printf('%064x',i),producer,memory_id,source_id,version,binding_position,kind
         FROM load_evidence CROSS JOIN n WHERE rowid=1;"
    ).unwrap();
    assert_eq!(record(&f, "demo", &input, true)["inserted"], 0);
    input["session_id"] = json!("new-session");
    let out = send(
        &f,
        &["evidence", "record", "--project", "demo"],
        &input.to_string(),
        false,
    );
    assert_eq!(out["error"], "evidence-full");
    let count: i64 = db
        .query_row("SELECT count(*) FROM load_evidence", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 4096);
}

#[test]
fn concurrent_reporters_count_a_single_session_once_across_both_kinds() {
    let f = fixture("dsh");
    let mut input = report(&f, "demo");
    let mut read = input["observations"][0].clone();
    read["kind"] = json!("tool-read");
    input["observations"].as_array_mut().unwrap().push(read);
    std::thread::scope(|scope| {
        let submit = || {
            record(&f, "demo", &input, true)["inserted"]
                .as_u64()
                .unwrap()
        };
        let first = scope.spawn(submit);
        let second = scope.spawn(submit);
        let mut counts = [first.join().unwrap(), second.join().unwrap()];
        counts.sort();
        assert_eq!(counts, [0, 2]);
    });
    let status = f.run(&["load-status", "--project", "demo"]);
    assert_eq!(status["items"][0]["recorded_sessions"], 1);
    assert_eq!(status["items"][0]["session_loaded"], "reported");
    assert_eq!(status["items"][0]["tool_read"], "reported");
}

#[test]
fn reports_survive_restart_but_do_not_advance_memory_history_or_follow_edits() {
    let f = fixture("dsh");
    let audit = f.run(&["audit"]);
    let mut input = report(&f, "demo");
    let first = record(&f, "demo", &input, true);
    assert_eq!(first["inserted"], 1);
    let retry = record(&f, "demo", &input, true);
    assert_eq!(retry["inserted"], 0);
    assert_eq!(retry["session_ref"], first["session_ref"]);
    input["session_id"] = json!("another-session");
    input["observations"][0]["kind"] = json!("tool-read");
    let second = record(&f, "demo", &input, true);
    assert_ne!(first["session_ref"], second["session_ref"]);
    let view = f.run(&["load-status", "--project", "demo"]);
    assert_eq!(view["items"][0]["session_loaded"], "reported");
    assert_eq!(view["items"][0]["tool_read"], "reported");
    assert_eq!(view["items"][0]["file_published"], "unknown");
    assert_eq!(f.run(&["audit"]), audit);
    let list = send(&f, LIST, "", true);
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    let id = first["session_ref"].as_str().unwrap();
    let one = f.run(&["evidence", "list", "--project", "demo", "--session", id]);
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
    let item = &one["items"][0];
    assert_eq!(item["producer"], "dsh-headless");
    assert_eq!(item["kind"], "session-loaded");
    assert_eq!(item["current"], true);
    for entry in fs::read_dir(f.dir().join("state")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = fs::read(path).unwrap();
            assert!(
                !bytes
                    .windows(SESSION.len())
                    .any(|w| w == SESSION.as_bytes())
            );
        }
    }
    f.replace("dsh/shared.md", b"revised");
    f.run(&["scan"]);
    record(&f, "demo", &input, false);
    let history = f.run(LIST);
    let rows = history["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["current"] == false));
    let view = f.run(&["load-status", "--project", "demo"]);
    assert_eq!(view["items"][0]["session_loaded"], "unknown");
    assert_eq!(view["items"][0]["tool_read"], "unknown");
}
