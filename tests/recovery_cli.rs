use rusqlite::Connection;
use serde_json::Value;
use std::{fs, process::Command};

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> Self {
        let fixture =
            Self(tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap());
        fs::create_dir(fixture.0.path().join("source")).unwrap();
        fixture.write("fixturefirst");
        fixture.register("source", "dsh");
        fixture
    }

    fn write(&self, text: &str) {
        fs::write(self.0.path().join("source/topic.md"), text).unwrap();
    }

    fn register(&self, path: &str, harness: &str) -> String {
        self.run(&[
            "root",
            "add",
            "--harness",
            harness,
            "--path",
            path,
            "--project",
            "demo",
        ])["root"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn invoke(&self, args: &[&str], success: bool) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(self.0.path())
            .args(["--state-dir", "state", "--json", "memory"])
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), success, "{args:?}: {err}");
        for bytes in [&out.stdout, &out.stderr] {
            let rendered = String::from_utf8_lossy(bytes);
            for marker in [
                "fixturefirst",
                "fixturesecond",
                "fixturethird",
                "blob_ref",
                "plaintext_hash",
            ] {
                assert!(!rendered.contains(marker));
            }
        }
        let result: Value =
            serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap();
        assert_eq!(result["schema_version"], 1);
        result
    }
    fn run(&self, args: &[&str]) -> Value {
        self.invoke(args, true)
    }

    fn preview_target(&self) -> Value {
        fs::create_dir(self.0.path().join("target")).unwrap();
        let root = self.register("target", "claude");
        let scan = self.run(&["scan"]);
        let memory = scan["items"][0]["memory_id"].as_str().unwrap();
        let bind = self.run(&[
            "projection",
            "bind",
            memory,
            "--root",
            &root,
            "--path",
            "shared.md",
        ]);
        let binding = bind["binding"]["binding_id"].as_str().unwrap();
        self.run(&["projection", "plan", binding])
    }
}

#[test]
fn restarted_watch_reports_a_possible_gap() {
    let f = Fixture::new();
    assert_eq!(
        f.run(&["watch", "--once"])["watch"]["gaps"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    f.write("fixturesecond");
    f.write("fixturethird");
    assert_eq!(
        f.run(&["watch", "--once"])["watch"]["gaps"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn one_shot_watch_imports_once_and_recovers_after_process_downtime() {
    let f = Fixture::new();
    let first = f.run(&["watch", "--once"]);
    let item = &first["watch"]["items"][0];
    assert_eq!(item["version"], 1);
    let memory = item["memory_id"].as_str().unwrap();
    assert!(f.0.path().join("state/ingress.sqlite3").exists());
    f.write("fixturesecond");
    f.write("fixturethird");
    let recovered = f.run(&["recover"]);
    assert!(!recovered["recovery"]["gaps"].as_array().unwrap().is_empty());
    assert_eq!(f.run(&["show", memory])["memory"]["version"], 2);
    f.run(&["recover"]);
    let again = f.run(&["scan"]);
    assert_eq!(again["items"][0]["version"], 2);
    assert_eq!(again["items"][0]["action"], "unchanged");
    assert!(again["gaps"].is_array());
}

#[test]
fn watch_retains_offline_observations_before_opening_the_store() {
    let f = Fixture::new();
    // A directory at the central database path simulates prolonged downtime.
    let db = f.0.path().join("state/memory.sqlite3");
    fs::create_dir(&db).unwrap();
    for text in ["fixturefirst", "fixturesecond"] {
        f.write(text);
        let failure = f.invoke(&["watch", "--once"], false);
        assert_eq!(failure["error"], "database");
    }
    let queue = Connection::open(f.0.path().join("state/ingress.sqlite3")).unwrap();
    let pending = || {
        queue
            .query_row(
                "SELECT count(*) FROM outbox WHERE acknowledged=0",
                [],
                |row| row.get::<_, u64>(0),
            )
            .unwrap()
    };
    assert_eq!(pending(), 2);
    fs::remove_dir(&db).unwrap();
    f.write("fixturethird");
    f.run(&["recover"]);
    assert_eq!(pending(), 0);
    let list = f.run(&["list"]);
    assert_eq!(list["memories"].as_array().unwrap().len(), 1);
    assert_eq!(list["memories"][0]["version"], 3);
}

#[test]
fn one_unavailable_root_does_not_block_other_captures() {
    let f = Fixture::new();
    fs::create_dir(f.0.path().join("other")).unwrap();
    f.register("other", "dsh");
    fs::write(f.0.path().join("other/topic.md"), "fixturesecond").unwrap();
    fs::rename(f.0.path().join("source"), f.0.path().join("offline")).unwrap();
    assert_eq!(
        f.invoke(&["watch", "--once"], false)["error"],
        "root-unavailable"
    );
    assert_eq!(f.run(&["list"])["memories"].as_array().unwrap().len(), 1);
}

struct Running(std::process::Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn offline_watch(f: &Fixture) -> (Running, impl Fn() -> Value) {
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
        sync::mpsc,
        time::{Duration, Instant},
    };
    let db = f.0.path().join("state/memory.sqlite3");
    fs::create_dir(&db).unwrap();
    let mut child = Running(
        Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(f.0.path())
            .args([
                "--state-dir",
                "state",
                "--json",
                "memory",
                "watch",
                "--interval-ms",
                "100",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let next = move || {
        let line = recv
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        assert!(!line.contains("fixturefirst") && !line.contains("fixturesecond"));
        let report: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(report["schema_version"], 1);
        report
    };
    // Wait for the actual failed delivery, not a guessed amount of time.
    assert_eq!(next()["delivery_error"], "database");
    (child, next)
}

#[test]
fn foreground_watch_delivers_queued_edits_after_a_central_outage() {
    let f = Fixture::new();
    let db = f.0.path().join("state/memory.sqlite3");
    let (child, next) = offline_watch(&f);
    f.write("fixturesecond");
    fs::remove_dir(&db).unwrap();
    loop {
        let report = next();
        if report["watch"]["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|i| i["version"] == 2))
        {
            break;
        }
    }
    drop(child);
    assert_eq!(f.run(&["list"])["memories"][0]["version"], 2);
}

#[test]
fn killed_watch_retains_the_original_event_until_its_snapshot_returns() {
    let f = Fixture::new();
    let state = f.0.path().join("state");
    let (mut child, _reports) = offline_watch(&f);
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    let db = state.join("memory.sqlite3");
    fs::remove_dir(&db).unwrap();
    let queue = Connection::open(state.join("ingress.sqlite3")).unwrap();
    let pending = || {
        queue
            .query_row(
                "SELECT event_id FROM outbox WHERE acknowledged=0",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
    };
    let event = pending();
    let vault = state.join("vault");
    let backup = state.join("offline-vault");
    fs::rename(&vault, &backup).unwrap();
    f.write("fixturesecond");
    assert_eq!(f.invoke(&["recover"], false)["error"], "snapshot-missing");
    assert_eq!(pending(), event);
    assert!(f.run(&["list"])["memories"].as_array().unwrap().is_empty());

    fs::rename(backup, vault).unwrap();
    assert_eq!(f.run(&["recover"])["recovery"]["delivered"], 2);
    assert_eq!(f.run(&["recover"])["recovery"]["delivered"], 0);
    assert_eq!(f.run(&["list"])["memories"][0]["version"], 2);
    let central = Connection::open(db).unwrap();
    let first: String = central
        .query_row(
            "SELECT event_id FROM events ORDER BY position LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(first, event);
}

#[test]
fn first_scan_after_publication_detects_an_already_removed_target() {
    let f = Fixture::new();
    let target = f.0.path().join("target");
    let preview = f.preview_target();
    let memory = preview["plan"]["memory_id"].as_str().unwrap();
    let binding = preview["plan"]["binding_id"].as_str().unwrap();
    let plan = preview["plan"]["plan_id"].as_str().unwrap();
    f.run(&["apply", plan]);
    // No scan between publication and the editor removing the target.
    fs::rename(target.join("shared.md"), target.join("archived.bak")).unwrap();
    let report = f.run(&["scan"]);
    assert!(
        report["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["action"] == "missing" && item["memory_id"] == memory)
    );
    assert_eq!(
        f.run(&["projection", "plan", binding])["plan"]["action"],
        "create"
    );
    assert!(!target.join("shared.md").exists());
}

#[test]
fn recovery_rechecks_ownership_and_only_completes_approved_writes() {
    let f = Fixture::new();
    let target = f.0.path().join("target");
    let preview = f.preview_target();
    let plan = preview["plan"]["plan_id"].as_str().unwrap();
    let report = f.run(&["recover"]);
    assert!(
        report["recovery"]["pending_plans"]
            .as_array()
            .unwrap()
            .iter()
            .any(|id| id == plan)
    );
    assert!(!target.join("shared.md").exists());

    let db = Connection::open(f.0.path().join("state/memory.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER stop_confirm BEFORE UPDATE OF status ON operations WHEN NEW.status='confirmed' BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
    f.invoke(&["apply", plan], false);
    db.execute_batch("DROP TRIGGER stop_confirm").unwrap();
    let status = || {
        db.query_row(
            "SELECT status FROM operations WHERE plan_id=?1",
            [plan],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    assert_eq!(status(), "prepared");
    fs::remove_file(target.join("shared.md")).unwrap();
    let registry = f.0.path().join("state/roots.json");
    let original = fs::read(&registry).unwrap();
    f.register("target", "dsh");
    f.invoke(&["recover"], false);
    assert!(!target.join("shared.md").exists());
    assert_eq!(status(), "prepared");
    fs::write(registry, original).unwrap();
    f.run(&["recover"]);
    assert_eq!(status(), "confirmed");
    assert_eq!(fs::read(target.join("shared.md")).unwrap(), b"fixturefirst");
}
