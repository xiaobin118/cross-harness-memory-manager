mod common;

use common::Fixture;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const SESSION: &str = "synthetic-session-canary";
const LIST: &[&str] = &["evidence", "list", "--project", "demo"];
const STATUS: &[&str] = &["load-status", "--project", "demo", "--authenticated-only"];

#[path = "agents/curation.rs"]
mod curation;
#[path = "agents/lineage.rs"]
mod lineage;

fn hex(bytes: &[u8]) -> String {
    let mut encoded = String::new();
    for byte in bytes {
        write!(encoded, "{byte:02x}").unwrap();
    }
    encoded
}

fn fixture() -> (Fixture, String, Value) {
    let f = Fixture::new();
    let root = f.register("dsh");
    f.replace("dsh/topic.md", b"private-topic-canary");
    f.run(&["scan"]);
    let item = &f.run(&["load-status", "--project", "demo"])["items"][0];
    let report = json!({
        "schema_version":1,"session_id":SESSION,"producer":"dsh-headless",
        "observations":[observation(item)]
    });
    (f, root, report)
}

fn observation(item: &Value) -> Value {
    json!({"memory_id":item["memory_id"],"source_id":item["source_id"],
       "binding_position":item["binding_position"],"version":item["version"],"kind":"session-loaded"})
}

struct Agent {
    id: String,
    key: SigningKey,
}

impl Agent {
    fn grant(f: &Fixture, root: &str, seed: u8) -> Self {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let response = f.run(&[
            "agent",
            "grant",
            "--project",
            "demo",
            "--root",
            root,
            "--public-key",
            &hex(key.verifying_key().as_bytes()),
        ]);
        let agent = &response["agent"];
        assert_eq!(agent["root_id"], root);
        assert_eq!(agent["revoked"], false);
        assert_eq!(agent["last_seq"], 0);
        Self {
            id: agent["agent_id"].as_str().unwrap().to_owned(),
            key,
        }
    }

    fn sign(&self, seq: u64, report: &Value) -> Value {
        let payload = json!({"schema_version":1,"agent_id":self.id,"project":"demo",
            "sequence":seq,"report":report})
        .to_string();
        let signature = self
            .key
            .sign(format!("chm-evidence-v1\n{payload}").as_bytes());
        json!({"payload":payload,"signature":hex(&signature.to_bytes())})
    }
}

fn command(f: &Fixture) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_chm"));
    command
        .current_dir(f.dir())
        .args(["--state-dir", "state", "--json", "memory", "evidence"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn sanitized(text: &str) {
    for marker in [
        SESSION,
        "private-topic-canary",
        "topic.md",
        "\"payload\"",
        "\"signature\"",
    ] {
        assert!(!text.contains(marker));
    }
}

fn submit(f: &Fixture, input: &Value, success: bool) -> Value {
    exchange(f, input, &["submit"], success)["receipt"].clone()
}

fn exchange(f: &Fixture, input: &Value, args: &[&str], success: bool) -> Value {
    let mut child = command(f)
        .args(args)
        .args(["--project", "demo"])
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.success(), success);
    sanitized(&String::from_utf8_lossy(&out.stdout));
    sanitized(&String::from_utf8_lossy(&out.stderr));
    if !success {
        assert!(out.stdout.is_empty());
    }
    let reply: Value =
        serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap();
    assert_eq!(reply["schema_version"], 1);
    if !success {
        assert!(reply["error"].is_string());
    }
    reply
}

fn digest(frame: &Value) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::new()
        .chain_update(b"chm-evidence-v1\n")
        .chain_update(frame["payload"].as_str().unwrap())
        .finalize())
}

fn terminate(f: &Fixture, frame: &Value, success: bool) -> Value {
    exchange(
        f,
        frame,
        &["terminate", "--expected-digest", &digest(frame)],
        success,
    )
}

#[test]
fn termination_distinguishes_published_bindings_from_noop_and_undo_receipts() {
    for existing_match in [false, true] {
        let (f, _, report) = fixture();
        let claude = f.register("claude");
        let agent = Agent::grant(&f, &claude, 73);
        if existing_match {
            f.replace("claude/shared.md", b"private-topic-canary");
        }
        let memory = report["observations"][0]["memory_id"].as_str().unwrap();
        let bound = f.run(&[
            "projection",
            "bind",
            memory,
            "--root",
            &claude,
            "--path",
            "shared.md",
        ]);
        let source = bound["binding"]["binding_id"].as_str().unwrap();
        let apply = |plan: Value| {
            f.run(&["apply", plan["plan"]["plan_id"].as_str().unwrap()])["receipt"].clone()
        };
        let publish = || apply(f.run(&["projection", "plan", source]));
        let target = || {
            f.run(STATUS)["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["source_id"] == source)
                .unwrap()
                .clone()
        };
        let first = publish();
        assert_eq!(first["changed"], !existing_match);
        let old = target();
        assert_eq!(old["binding_position"], first["position"]);
        let repeated = publish();
        assert_eq!(repeated["changed"], false);
        assert_ne!(repeated["position"], first["position"]);
        assert_eq!(target()["binding_position"], first["position"]);
        let mut invalid = vec![repeated["position"].clone()];
        let reason = if existing_match {
            f.replace("claude/shared.md", b"revision two");
            "stale-version"
        } else {
            let undo = apply(f.run(&["undo", first["operation_id"].as_str().unwrap()]));
            invalid.push(undo["position"].clone());
            publish();
            "stale-binding"
        };
        f.run(&["scan"]);
        assert_eq!(target()["accepts_evidence"], true);
        let sign = |event: Value| {
            agent.sign(
                1,
                &json!({
                    "schema_version":1, "session_id":SESSION,
                    "producer":"external", "observations":[event]
                }),
            )
        };
        for position in invalid {
            let mut event = observation(&old);
            event["binding_position"] = position;
            let frame = sign(event);
            assert_eq!(
                exchange(&f, &frame, &["submit"], false)["error"],
                "invalid-input"
            );
            assert_eq!(terminate(&f, &frame, false)["error"], "invalid-input");
        }
        assert_eq!(
            f.run(&["agent", "list", "--project", "demo"])["items"][0]["last_seq"],
            0
        );
        let real = sign(observation(&old));
        assert_eq!(terminate(&f, &real, true)["termination"]["reason"], reason);
        assert_eq!(f.run(LIST)["items"], json!([]));
    }
}

#[test]
fn termination_requires_a_known_older_endpoint_and_the_original_authorized_frame() {
    let (f, root, report) = fixture();
    let a = Agent::grant(&f, &root, 70);
    let original = a.sign(1, &report);
    assert_eq!(terminate(&f, &original, false)["error"], "not-stale");
    f.replace("dsh/topic.md", b"new");
    f.run(&["scan"]);
    assert_eq!(
        exchange(&f, &original, &["submit"], false)["error"],
        "stale-version"
    );
    assert_eq!(
        exchange(
            &f,
            &original,
            &["terminate", "--expected-digest", &"e".repeat(64)],
            false
        )["error"],
        "invalid-input"
    );
    let mut bad = original.clone();
    bad["signature"] = json!("0".repeat(128));
    assert_eq!(terminate(&f, &bad, false)["error"], "agent-denied");
    assert_eq!(
        terminate(&f, &a.sign(2, &report), false)["error"],
        "sequence-gap"
    );
    for (key, value) in [
        ("version", json!(0)),
        ("version", json!(9)),
        ("binding_position", json!(0)),
        ("binding_position", json!(9)),
        ("memory_id", json!("other")),
        ("source_id", json!("f".repeat(64))),
    ] {
        let mut mixed = report.clone();
        let mut row = mixed["observations"][0].clone();
        row[key] = value;
        mixed["observations"].as_array_mut().unwrap().push(row);
        assert_eq!(
            terminate(&f, &a.sign(1, &mixed), false)["error"],
            "invalid-input"
        );
    }
    f.register("claude");
    f.replace("claude/shared.md", b"other root");
    f.run(&["scan"]);
    let items = f.run(STATUS);
    let other = items["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["root_id"] != root)
        .unwrap();
    let mut mixed = report.clone();
    mixed["observations"]
        .as_array_mut()
        .unwrap()
        .push(observation(other));
    assert_eq!(
        terminate(&f, &a.sign(1, &mixed), false)["error"],
        "scope-mismatch"
    );
    assert_eq!(
        f.run(&["agent", "list", "--project", "demo"])["items"][0]["last_seq"],
        0
    );
    let terminal = terminate(&f, &original, true);
    assert_eq!(
        terminal,
        json!({"schema_version":1,"termination":{
        "agent_id":a.id,"sequence":1,"reason":"stale-version","payload_digest":digest(&original)}})
    );
    assert_eq!(terminate(&f, &original, true), terminal);
    assert_eq!(exchange(&f, &original, &["submit"], true), terminal);
    assert_eq!(exchange(&f, &original, &["serve"], true), terminal);
    assert_eq!(
        terminate(&f, &a.sign(1, &mixed), false)["error"],
        "sequence-gap"
    );
    assert_eq!(f.run(LIST)["items"], json!([]));
    f.run(&["agent", "revoke", "--project", "demo", "--agent", &a.id]);
    assert_eq!(terminate(&f, &original, false)["error"], "agent-denied");
    submit(&f, &original, false);
}

#[test]
fn missing_input_is_not_terminal_but_a_reconfirmed_binding_supersedes_the_old_position() {
    let (f, root, report) = fixture();
    let a = Agent::grant(&f, &root, 72);
    let frame = a.sign(1, &report);
    fs::remove_file(f.dir().join("dsh/topic.md")).unwrap();
    f.run(&["scan"]);
    assert_eq!(terminate(&f, &frame, false)["error"], "invalid-input");
    f.replace("dsh/topic.md", b"private-topic-canary");
    f.run(&["scan"]);
    let now = &f.run(STATUS)["items"][0];
    assert_eq!(now["version"], report["observations"][0]["version"]);
    assert_ne!(
        now["binding_position"],
        report["observations"][0]["binding_position"]
    );
    assert_eq!(
        exchange(&f, &frame, &["submit"], false)["error"],
        "stale-binding"
    );
    let end = terminate(&f, &frame, true);
    assert_eq!(end["termination"]["reason"], "stale-binding");
    assert_eq!(f.run(LIST)["items"], json!([]));
    // Replaying the last confirmed frame requires no functioning ingress.
    let ingress = rusqlite::Connection::open(f.dir().join("state/ingress.sqlite3")).unwrap();
    ingress.pragma_update(None, "user_version", 99).unwrap();
    assert_eq!(exchange(&f, &frame, &["submit"], true), end);
}

#[test]
fn termination_and_submission_serialize_and_never_reclassify_committed_success() {
    let (f, root, report) = fixture();
    let a = Agent::grant(&f, &root, 71);
    let success = a.sign(1, &report);
    let first = submit(&f, &success, true);
    f.replace("dsh/topic.md", b"new");
    f.run(&["scan"]);
    let replay = terminate(&f, &success, true);
    assert_eq!(replay["receipt"]["payload_digest"], first["payload_digest"]);
    assert_eq!(replay["receipt"]["inserted"], 0);
    assert!(replay.get("termination").is_none());
    let stale = a.sign(2, &report);
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let manager = scope.spawn(|| {
            barrier.wait();
            terminate(&f, &stale, true)
        });
        let sender = scope.spawn(|| {
            barrier.wait();
            exchange(&f, &stale, &["serve"], true)
        });
        let reply = sender.join().unwrap();
        let terminal = manager.join().unwrap();
        assert!(reply == terminal || reply["error"] == "stale-version");
        assert_eq!(exchange(&f, &stale, &["submit"], true), terminal);
    });
    assert_eq!(f.run(LIST)["items"].as_array().unwrap().len(), 1);
    let mut current = report;
    current["observations"][0] = observation(&f.run(STATUS)["items"][0]);
    assert_eq!(submit(&f, &a.sign(3, &current), true)["inserted"], 1);
    assert_eq!(terminate(&f, &stale, false)["error"], "sequence-gap");
    assert_eq!(f.run(STATUS)["items"][0]["authenticated_sessions"], 1);
}

#[test]
fn signed_receipts_identify_the_payload_even_when_the_session_repeats() {
    use sha2::{Digest, Sha256};
    let (f, root, report) = fixture();
    let agent = Agent::grant(&f, &root, 44);
    let first = agent.sign(1, &report);
    let expected = Sha256::new()
        .chain_update(b"chm-evidence-v1\n")
        .chain_update(first["payload"].as_str().unwrap())
        .finalize();
    let receipt = submit(&f, &first, true);
    assert_eq!(receipt["payload_digest"], hex(&expected));
    let retry = submit(&f, &first, true);
    assert_eq!(retry["payload_digest"], receipt["payload_digest"]);
    assert_eq!(retry["inserted"], 0);
    let next = submit(&f, &agent.sign(2, &report), true);
    assert_eq!(next["session_ref"], receipt["session_ref"]);
    assert_ne!(next["payload_digest"], receipt["payload_digest"]);
    assert_eq!(next["inserted"], 0);
}

#[test]
fn committed_retry_is_independent_of_ingress_availability() {
    let (f, root, report) = fixture();
    let agent = Agent::grant(&f, &root, 42);
    let envelope = agent.sign(1, &report);
    let first = submit(&f, &envelope, true);
    assert_eq!(first["inserted"], 1);
    let ingress = rusqlite::Connection::open(f.dir().join("state/ingress.sqlite3")).unwrap();
    assert_eq!(
        ingress
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    ingress.pragma_update(None, "user_version", 2).unwrap();
    let retry = submit(&f, &envelope, true);
    assert_eq!(retry["session_ref"], first["session_ref"]);
    assert_eq!(retry["inserted"], 0);
    submit(&f, &agent.sign(2, &report), false);
    assert_eq!(
        f.run(&["agent", "list", "--project", "demo"])["items"][0]["last_seq"],
        1
    );
    ingress.pragma_update(None, "user_version", 1).unwrap();
    assert_eq!(f.run(LIST)["items"].as_array().unwrap().len(), 1);
}

#[test]
fn disconnected_submit_stdout_returns_io_error_after_commit() {
    let (f, root, report) = fixture();
    let agent = Agent::grant(&f, &root, 43);
    let envelope = agent.sign(1, &report);
    let mut child = command(&f)
        .args(["submit", "--project", "demo"])
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(envelope.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    let error: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(error["error"], "io");
    assert_eq!(submit(&f, &envelope, true)["inserted"], 0);
    assert_eq!(f.run(LIST)["items"].as_array().unwrap().len(), 1);
}

#[test]
fn bad_signature_wrong_project_or_mixed_roots_cannot_spend_a_sequence() {
    let (f, root, report) = fixture();
    let agent = Agent::grant(&f, &root, 11);
    assert_eq!(
        f.run(&["agent", "list", "--project", "other"])["items"],
        json!([])
    );
    let mut impersonated = agent.sign(1, &report);
    let bytes = format!(
        "chm-evidence-v1\n{}",
        impersonated["payload"].as_str().unwrap()
    );
    let foreign = SigningKey::from_bytes(&[91; 32]);
    impersonated["signature"] = json!(hex(&foreign.sign(bytes.as_bytes()).to_bytes()));
    submit(&f, &impersonated, false);
    fs::create_dir(f.dir().join("another")).unwrap();
    f.replace("another/topic.md", b"another-file");
    let added = f.run(&[
        "root",
        "add",
        "--project",
        "demo",
        "--harness",
        "dsh",
        "--path",
        "another",
    ]);
    f.run(&["scan"]);
    let view = f.run(STATUS);
    assert_eq!(view["items"].as_array().unwrap().len(), 2);
    for item in view["items"].as_array().unwrap() {
        if item["source_id"] == report["observations"][0]["source_id"] {
            assert_eq!(item["root_id"], root);
        } else {
            assert_eq!(item["root_id"], added["root"]["id"]);
        }
    }
    let other = view["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["source_id"] != report["observations"][0]["source_id"])
        .unwrap();
    let mut mixed = report.clone();
    mixed["observations"]
        .as_array_mut()
        .unwrap()
        .push(observation(other));
    submit(&f, &agent.sign(1, &mixed), false);

    let mut invalid = agent.sign(1, &report);
    let payload = invalid["payload"]
        .as_str()
        .unwrap()
        .replace("demo", "other");
    invalid["payload"] = json!(payload);
    submit(&f, &invalid, false);
    invalid["signature"] = json!(hex(&agent
        .key
        .sign(format!("chm-evidence-v1\n{payload}").as_bytes())
        .to_bytes()));
    submit(&f, &invalid, false);
    let mut modified = agent.sign(1, &report);
    modified["payload"] = json!(
        modified["payload"]
            .as_str()
            .unwrap()
            .replace("session-loaded", "tool-read")
    );
    submit(&f, &modified, false);
    submit(&f, &agent.sign(2, &report), false);
    assert_eq!(f.run(LIST)["items"], json!([]));
    assert_eq!(
        f.run(&["agent", "list", "--project", "demo"])["items"][0]["last_seq"],
        0
    );
    assert_eq!(submit(&f, &agent.sign(1, &report), true)["inserted"], 1);
}

#[test]
fn exact_retry_after_forget_does_not_restore_a_forgotten_session() {
    let (f, root, mut report) = fixture();
    let agent = Agent::grant(&f, &root, 22);
    let first = agent.sign(1, &report);
    let receipt = submit(&f, &first, true);
    assert_eq!(submit(&f, &first, true)["inserted"], 0);
    report["session_id"] = json!("different-session");
    submit(&f, &agent.sign(1, &report), false);
    let id = receipt["session_ref"].as_str().unwrap();
    let forget = f.run(&["evidence", "forget", "--project", "demo", "--session", id]);
    assert_eq!(forget["receipt"]["deleted"], 1);
    assert_eq!(submit(&f, &first, true)["inserted"], 0);
    assert_eq!(f.run(LIST)["items"], json!([]));
    assert_eq!(submit(&f, &agent.sign(2, &report), true)["inserted"], 1);
    submit(&f, &first, false);
    for entry in fs::read_dir(f.dir().join("state")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = fs::read(path).unwrap();
            for value in [SESSION, first["signature"].as_str().unwrap()] {
                assert!(!bytes.windows(value.len()).any(|b| b == value.as_bytes()));
            }
        }
    }
}

#[test]
fn unsigned_legacy_reports_never_gain_agent_credit() {
    let (f, root, report) = fixture();
    let agent = Agent::grant(&f, &root, 33);
    let mut child = command(&f)
        .args(["record", "--project", "demo"])
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(report.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let unsigned: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(unsigned["receipt"].get("payload_digest").is_none());
    let view = f.run(STATUS);
    assert_eq!(view["items"][0]["session_loaded"], "unknown");
    assert_eq!(view["items"][0]["authenticated_sessions"], 0);
    assert_eq!(submit(&f, &agent.sign(1, &report), true)["inserted"], 1);
    let view = f.run(STATUS);
    assert_eq!(view["items"][0]["session_loaded"], "reported");
    assert_eq!(view["items"][0]["authenticated_sessions"], 1);
    assert_eq!(f.run(LIST)["items"].as_array().unwrap().len(), 2);
}

struct Running(Child);

#[test]
fn concurrent_duplicate_submissions_commit_once_and_regrant_has_a_new_identity() {
    let (f, root, report) = fixture();
    let a = Agent::grant(&f, &root, 66);
    let signed = a.sign(1, &report);
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let write = || {
            barrier.wait();
            submit(&f, &signed, true)
        };
        let first = scope.spawn(write);
        let second = scope.spawn(write);
        let (x, y) = (first.join().unwrap(), second.join().unwrap());
        assert_eq!(x["session_ref"], y["session_ref"]);
        assert!(x["payload_digest"].is_string());
        assert_eq!(x["payload_digest"], y["payload_digest"]);
        assert_eq!(
            x["inserted"].as_u64().unwrap() + y["inserted"].as_u64().unwrap(),
            1
        );
    });
    assert_eq!(f.run(LIST)["items"].as_array().unwrap().len(), 1);
    f.run(&["agent", "revoke", "--project", "demo", "--agent", &a.id]);
    let b = Agent::grant(&f, &root, 66);
    assert_ne!(a.id, b.id);
    submit(&f, &signed, false);
    assert_eq!(f.run(STATUS)["items"][0]["authenticated_sessions"], 0);
    assert_eq!(submit(&f, &b.sign(1, &report), true)["inserted"], 1);
    assert_eq!(f.run(STATUS)["items"][0]["authenticated_sessions"], 1);
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn serving_recovers_after_oversized_input_and_rechecks_revocation_while_running() {
    let (f, root, report) = fixture();
    let a = Agent::grant(&f, &root, 44);
    let b = Agent::grant(&f, &root, 55);
    let mut server = Running(
        command(&f)
            .args(["serve", "--project", "demo"])
            .spawn()
            .unwrap(),
    );
    let stdout = server.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let mut input = server.0.stdin.take().unwrap();
    let mut exchange = |line: &str| -> Value {
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
        let text = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        sanitized(&text);
        serde_json::from_str(&text).unwrap()
    };
    let a1 = a.sign(1, &report).to_string();
    assert_eq!(exchange(&a1)["receipt"]["inserted"], 1);
    assert!(exchange(&"x".repeat(256 * 1024))["error"].is_string());
    assert!(exchange("{")["error"].is_string());
    let b1 = b.sign(1, &report).to_string();
    let first = exchange(&b1);
    assert_eq!(first["receipt"]["inserted"], 1);
    assert!(first["receipt"]["payload_digest"].is_string());
    assert_eq!(f.run(STATUS)["items"][0]["authenticated_sessions"], 2);
    let revoked = f.run(&["agent", "revoke", "--project", "demo", "--agent", &a.id]);
    assert_eq!(revoked["agent"]["revoked"], true);
    assert!(exchange(&a.sign(2, &report).to_string())["error"].is_string());
    let retry = exchange(&b1);
    assert_eq!(retry["receipt"]["inserted"], 0);
    assert_eq!(
        first["receipt"]["payload_digest"],
        retry["receipt"]["payload_digest"]
    );
    assert_eq!(f.run(STATUS)["items"][0]["authenticated_sessions"], 1);
    let history = f.run(LIST);
    let rows = history["items"].as_array().unwrap();
    assert!(
        rows.iter()
            .any(|r| r["agent_id"] == b.id && r["current"] == true)
    );
    assert!(
        !rows
            .iter()
            .any(|r| r["agent_id"] == a.id && r["current"] == true)
    );
    drop(input);
    assert!(server.0.wait().unwrap().success());
    reader.join().unwrap();
    assert!(rx.try_recv().is_err());
}
