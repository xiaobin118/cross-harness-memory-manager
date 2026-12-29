mod common;
use common::Fixture;
use serde_json::{Value, json};
use std::{fs, process::Command};

fn fail(f: &Fixture, args: &[&str], error: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args(["--state-dir", "state", "--json", "memory"])
        .args(args)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let report: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(report["error"], error);
}

fn status(f: &Fixture, project: &str) -> Value {
    f.run(&["root", "status", "--project", project])["items"].clone()
}

#[test]
fn pinned_batch_rejects_drift_even_beyond_the_render_limit() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard");
    f.replace("dsh/second.md", b"banyan");
    f.run(&["scan"]);
    let find = |q: &str| {
        f.run(&["search", q, "--project", "demo"])["memories"][0]["memory_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first = find("orchard");
    let ids = format!("{},{}", find("banyan"), first);
    let pinned = [
        "context",
        "--project",
        "demo",
        "--ids",
        &ids,
        "--expect-version",
        "1,1",
        "--max-items",
        "1",
    ];
    assert_eq!(f.run(&pinned)["items"][0]["body"], "banyan");
    f.replace("dsh/topic.md", b"garden");
    f.run(&["scan"]);
    assert_eq!(find("garden"), first);
    fail(&f, &pinned, "stale-version");
    assert_eq!(
        f.run(&["context", "--project", "demo", "--ids", &first])["items"][0]["body"],
        "garden"
    );
    fail(
        &f,
        &[
            "context",
            "--project",
            "demo",
            "--ids",
            &ids,
            "--expect-version",
            "1",
        ],
        "invalid-input",
    );
    fail(
        &f,
        &[
            "context",
            "--project",
            "demo",
            "--ids",
            &format!("{first},{first}"),
            "--expect-version",
            "2,2",
        ],
        "invalid-input",
    );
    let row = f.run(&["load-status", "--project", "demo"])["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["memory_id"] == first)
        .unwrap()
        .clone();
    let binding = format!(
        "{}@{}",
        row["source_id"].as_str().unwrap(),
        row["binding_position"]
    );
    let args = [
        "context",
        "--project",
        "demo",
        "--ids",
        &first,
        "--expect-version",
        "2",
        "--expect-binding",
        &binding,
    ];
    assert_eq!(f.run(&args)["items"][0]["body"], "garden");
    let other = format!(
        "{}@{}",
        row["source_id"].as_str().unwrap(),
        row["binding_position"].as_u64().unwrap() + 1
    );
    fail(
        &f,
        &[&args[..8], &[other.as_str()][..]].concat(),
        "stale-version",
    );
}

#[test]
fn failed_capture_warns_offline_readers_even_with_no_pending_delivery() {
    let f = Fixture::new();
    let root = f.register("dsh");
    let before = status(&f, "demo");
    assert_eq!(before[0]["root_id"], root);
    assert_eq!(before[0]["scanned"], false);
    assert!(!f.dir().join("state/ingress.sqlite3").exists());
    f.replace("dsh/topic.md", b"orchard");
    let scan = f.run(&["scan"]);
    let id = scan["items"][0]["memory_id"].as_str().unwrap();
    let last = status(&f, "demo")[0]["last_success_at"].clone();
    assert!(last.is_number());
    f.replace("dsh/topic.md", b"garden");
    f.replace("dsh/blocked.md", b"api_key=synthetic-fixture");
    fail(&f, &["scan"], "key-unavailable");
    let dirty = &status(&f, "demo")[0];
    assert_eq!(dirty["dirty"], true);
    assert_eq!(dirty["last_success_at"], last);
    assert_eq!(dirty["pending"], 0);
    let context = ["context", "--project", "demo", "--ids", id];
    let old = f.run(&context);
    assert_eq!(old["items"][0]["body"], "orchard");
    assert_eq!(
        old["items"][0]["capture_warnings"],
        json!(["capture-dirty"])
    );
    let strict = [&context[..], &["--require-clean"]].concat();
    fail(&f, &strict, "capture-not-clean");
    fs::remove_file(f.dir().join("dsh/blocked.md")).unwrap();
    f.run(&["scan"]);
    assert_eq!(f.run(&strict)["items"][0]["body"], "garden");
    assert_eq!(status(&f, "demo")[0]["dirty"], false);
}

#[test]
fn broken_project_does_not_hold_up_an_independent_scan() {
    let f = Fixture::new();
    f.register("dsh");
    fs::rename(f.dir().join("dsh"), f.dir().join("offline")).unwrap();
    fs::create_dir(f.dir().join("healthy")).unwrap();
    f.run(&[
        "root",
        "add",
        "--harness",
        "dsh",
        "--project",
        "other",
        "--path",
        "healthy",
    ]);
    f.replace("healthy/topic.md", b"orchard");
    for _ in 0..2 {
        fail(&f, &["scan"], "root-unavailable");
        let hits = f.run(&["search", "orchard", "--project", "other"]);
        assert_eq!(hits["memories"][0]["version"], 1);
        assert_eq!(status(&f, "other")[0]["pending"], 0);
        assert_eq!(status(&f, "demo")[0]["dirty"], true);
    }
    fs::rename(f.dir().join("offline"), f.dir().join("dsh")).unwrap();
    f.run(&["scan"]);
    assert_eq!(status(&f, "demo")[0]["dirty"], false);
}

#[test]
fn failed_scan_and_watch_do_not_consume_an_unreported_gap() {
    for args in [&["scan"][..], &["watch", "--once"][..]] {
        let f = Fixture::new();
        let root = f.register("dsh");
        f.replace("dsh/topic.md", b"orchard");
        let scan = f.run(&["scan"]);
        let id = scan["items"][0]["memory_id"].as_str().unwrap();
        fs::create_dir(f.dir().join("other")).unwrap();
        f.run(&[
            "root",
            "add",
            "--harness",
            "dsh",
            "--project",
            "other",
            "--path",
            "other",
        ]);
        fs::rename(f.dir().join("other"), f.dir().join("offline")).unwrap();
        let state = f.dir().join("state");
        let vault = chm::reconcile::open_vault(&state).unwrap();
        chm::collector::Collector::open(&state, &vault)
            .unwrap()
            .mark_dirty(&root)
            .unwrap();
        f.replace("dsh/topic.md", b"second");
        fail(&f, args, "root-unavailable");
        let info = &status(&f, "demo")[0];
        assert_eq!(info["gap"], true);
        assert_eq!(info["pending"], 0);
        assert_eq!(f.run(&["show", id])["memory"]["version"], 2);
        let strict = [
            "context",
            "--project",
            "demo",
            "--ids",
            id,
            "--require-clean",
        ];
        fail(&f, &strict, "capture-not-clean");
        assert_eq!(f.run(&["scan", "--project", "demo"])["gaps"], json!([root]));
        assert_eq!(f.run(&strict)["items"][0]["body"], "second");
        assert_eq!(f.run(&["scan", "--project", "demo"])["gaps"], json!([]));
    }
}

#[test]
fn gap_consumption_is_atomic_across_roots() {
    let f = Fixture::new();
    let first = f.register("dsh");
    let second = f.register("claude");
    f.run(&["scan"]);
    let ingress = rusqlite::Connection::open(f.dir().join("state/ingress.sqlite3")).unwrap();
    ingress
        .execute_batch(&format!(
            "UPDATE streams SET gap=1;
         CREATE TRIGGER stop_clear BEFORE UPDATE OF gap ON streams
         WHEN NEW.gap=0 AND NEW.root_id='{second}'
         BEGIN SELECT RAISE(ABORT,'lost gap'); END;"
        ))
        .unwrap();
    fail(&f, &["scan"], "database");
    assert!(
        status(&f, "demo")
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["gap"] == true)
    );
    ingress.execute_batch("DROP TRIGGER stop_clear").unwrap();
    assert_eq!(f.run(&["scan"])["gaps"], json!([first, second]));
}

#[test]
fn failed_echo_does_not_skip_another_projects_delivery_or_recheck() {
    let f = Fixture::new();
    let broken = f.register("dsh");
    fs::create_dir(f.dir().join("healthy")).unwrap();
    f.run(&[
        "root",
        "add",
        "--harness",
        "dsh",
        "--project",
        "other",
        "--path",
        "healthy",
    ]);
    f.replace("healthy/topic.md", b"orchard");
    f.run(&["scan"]);
    let state = f.dir().join("state");
    let vault = chm::reconcile::open_vault(&state).unwrap();
    f.replace("dsh/topic.md", b"broken");
    chm::collector::Collector::open(&state, &vault)
        .unwrap()
        .capture(&broken)
        .unwrap();
    let ingress = rusqlite::Connection::open(state.join("ingress.sqlite3")).unwrap();
    ingress
        .execute(
            "UPDATE outbox SET echo_plan='missing-plan' WHERE acknowledged=0",
            [],
        )
        .unwrap();
    // Clear the comparison watermark to require a recheck on unchanged bytes.
    let central = rusqlite::Connection::open(state.join("memory.sqlite3")).unwrap();
    central
        .execute("UPDATE bindings SET last_head=NULL", [])
        .unwrap();
    f.replace("healthy/new.md", b"banyan");
    fail(&f, &["scan"], "item-missing");
    assert_eq!(status(&f, "demo")[0]["pending"], 1);
    assert_eq!(status(&f, "other")[0]["pending"], 0);
    assert_eq!(
        f.run(&["search", "banyan", "--project", "other"])["memories"][0]["version"],
        1
    );
    let count: i64 = central
        .query_row(
            "SELECT count(*) FROM bindings WHERE last_action='confirmed' AND last_head=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    ingress
        .execute("UPDATE outbox SET echo_plan=NULL WHERE acknowledged=0", [])
        .unwrap();
    f.run(&["scan"]);
    assert_eq!(status(&f, "demo")[0]["pending"], 0);

    // Simulate a lost ACK restored with a different delivery for a known event.
    ingress
        .execute(
            "UPDATE outbox SET acknowledged=0,echo_plan='different' WHERE root_id=?1",
            [&broken],
        )
        .unwrap();
    f.replace("healthy/new.md", b"pineapple");
    fail(&f, &["scan"], "event-id-conflict");
    assert_eq!(status(&f, "demo")[0]["pending"], 1);
    assert_eq!(status(&f, "other")[0]["pending"], 0);
    assert_eq!(
        f.run(&["search", "pineapple", "--project", "other"])["memories"][0]["version"],
        2
    );
}

#[test]
fn pre_upgrade_queue_reports_unknown_time_until_successful_scan() {
    let f = Fixture::new();
    f.register("dsh");
    f.run(&["scan"]);
    let ingress = rusqlite::Connection::open(f.dir().join("state/ingress.sqlite3")).unwrap();
    ingress
        .execute_batch(
            "DROP TRIGGER IF EXISTS capture_completed; DROP TABLE IF EXISTS capture_times;",
        )
        .unwrap();
    let old = &status(&f, "demo")[0];
    assert_eq!(old["scanned"], true);
    assert_eq!(old["last_success_at"], Value::Null);
    f.run(&["scan"]);
    assert!(status(&f, "demo")[0]["last_success_at"].is_number());
}

#[test]
fn retain_same_project_order_and_capture_health_when_central_is_offline() {
    let f = Fixture::new();
    let dsh = f.register("dsh");
    f.register("claude");
    f.replace("dsh/topic.md", b"first");
    let scan = f.run(&["scan"]);
    let id = scan["items"][0]["memory_id"].as_str().unwrap();
    fs::rename(f.dir().join("claude"), f.dir().join("away")).unwrap();
    f.replace("dsh/topic.md", b"second");
    fail(&f, &["scan"], "root-unavailable");
    f.replace("dsh/topic.md", b"third");
    fail(&f, &["scan"], "root-unavailable");
    assert_eq!(f.run(&["show", id])["memory"]["version"], 1);
    fail(
        &f,
        &[
            "context",
            "--project",
            "demo",
            "--ids",
            id,
            "--require-clean",
        ],
        "capture-not-clean",
    );
    let central = f.dir().join("state/memory.sqlite3");
    let away = f.dir().join("state/away");
    fs::rename(&central, &away).unwrap();
    fs::create_dir(&central).unwrap();
    let captures = status(&f, "demo");
    assert_eq!(captures[0]["root_id"], dsh);
    assert_eq!(captures[0]["pending"], 2);
    fs::remove_dir(&central).unwrap();
    fs::rename(away, central).unwrap();
    fs::rename(f.dir().join("away"), f.dir().join("claude")).unwrap();
    f.run(&["scan"]);
    assert_eq!(f.run(&["show", id])["memory"]["version"], 3);
    assert_eq!(status(&f, "demo")[0]["pending"], 0);
}
