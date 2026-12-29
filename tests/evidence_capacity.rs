mod common;

use common::Fixture;
use ed25519_dalek::{Signer, SigningKey};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    fs,
    io::Write,
    process::{Command, Stdio},
};

const LOAD: &str = "session-loaded";
const READ: &str = "tool-read";

fn hex(bytes: &[u8]) -> String {
    let mut encoded = String::new();
    for byte in bytes {
        write!(encoded, "{byte:02x}").unwrap();
    }
    encoded
}

struct Reporter {
    project: &'static str,
    agent: String,
    key: SigningKey,
    endpoint: Value,
}

impl Reporter {
    fn new(f: &Fixture, project: &'static str) -> Self {
        let path = if project == "demo" {
            f.register("dsh");
            "dsh"
        } else {
            fs::create_dir(f.dir().join(project)).unwrap();
            f.run(&[
                "root",
                "add",
                "--harness",
                "dsh",
                "--project",
                project,
                "--path",
                project,
            ]);
            project
        };
        f.replace(&format!("{path}/topic.md"), b"private-topic-canary");
        f.run(&["scan", "--project", project]);
        let endpoint = f.run(&["load-status", "--project", project])["items"][0].clone();
        let key = SigningKey::from_bytes(&[42; 32]);
        let grant = f.run(&[
            "agent",
            "grant",
            "--project",
            project,
            "--root",
            endpoint["root_id"].as_str().unwrap(),
            "--public-key",
            &hex(key.verifying_key().as_bytes()),
        ]);
        Self {
            project,
            agent: grant["agent"]["agent_id"].as_str().unwrap().to_owned(),
            key,
            endpoint,
        }
    }

    fn sign(&self, sequence: u64, session: &str, kinds: &[&str]) -> Value {
        let item = &self.endpoint;
        let observations: Vec<_> = kinds.iter().map(|kind| json!({
            "memory_id":item["memory_id"], "source_id":item["source_id"],
            "binding_position":item["binding_position"], "version":item["version"], "kind":kind
        })).collect();
        let payload = json!({
            "schema_version":1, "agent_id":self.agent, "project":self.project, "sequence":sequence,
            "report":{"schema_version":1, "session_id":session, "producer":"external",
                      "observations":observations}
        })
        .to_string();
        let signature = self
            .key
            .sign(format!("chm-evidence-v1\n{payload}").as_bytes());
        json!({"payload":payload,"signature":hex(&signature.to_bytes())})
    }

    fn submit(&self, f: &Fixture, envelope: &Value, error: Option<&str>) -> Value {
        evidence(f, "submit", self.project, Some(envelope), error)["receipt"].clone()
    }

    fn cursor(&self, f: &Fixture) -> Value {
        f.run(&["agent", "list", "--project", self.project])["items"][0]["last_seq"].clone()
    }
}

fn evidence(
    f: &Fixture,
    action: &str,
    project: &str,
    input: Option<&Value>,
    error: Option<&str>,
) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args([
            "--state-dir",
            "state",
            "--json",
            "memory",
            "evidence",
            action,
            "--project",
            project,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(input) = input {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    if let Some(code) = error {
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let reply: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(reply, json!({"schema_version":1, "error":code}));
        return reply;
    }
    assert!(
        out.status.success(),
        "{action}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    serde_json::from_slice(&out.stdout).unwrap()
}

fn capacity(f: &Fixture, project: &str) -> Value {
    evidence(f, "capacity", project, None, None)
}

#[test]
fn redacted_capacity_counts_revoked_and_expired_rows_even_when_ingress_is_unavailable() {
    let f = Fixture::new();
    let demo = Reporter::new(&f, "demo");
    let first = demo.submit(&f, &demo.sign(1, "private-session", &[LOAD, READ]), None);
    demo.submit(&f, &demo.sign(2, "expired-session", &[READ]), None);
    f.replace("dsh/topic.md", b"revised-topic-canary");
    f.run(&["scan"]);
    f.run(&[
        "agent",
        "revoke",
        "--project",
        "demo",
        "--agent",
        &demo.agent,
    ]);
    let db = Connection::open(f.dir().join("state/memory.sqlite3")).unwrap();
    let now: i64 = db
        .query_row("SELECT unixepoch()", [], |r| r.get(0))
        .unwrap();
    db.execute(
        "UPDATE load_evidence SET recorded_at=?1 - 86400 * CASE
           WHEN session_ref<>?2 THEN 30 WHEN kind='tool-read' THEN 29 ELSE 28 END",
        params![now, first["session_ref"].as_str().unwrap()],
    )
    .unwrap();
    let ingress = Connection::open(f.dir().join("state/ingress.sqlite3")).unwrap();
    ingress.pragma_update(None, "user_version", 2).unwrap();
    evidence(&f, "list", "demo", None, Some("database-incompatible"));
    let expected = json!({"schema_version":1, "capacity":{
        "active":2, "expired":1, "limit":4096, "remaining":4094, "oldest_expires_at":now+86400
    }});
    assert_eq!(capacity(&f, "demo"), expected);
    assert_eq!(
        capacity(&f, "empty"),
        json!({"schema_version":1, "capacity":{
            "active":0, "expired":0, "limit":4096, "remaining":4096, "oldest_expires_at":null
        }})
    );
    evidence(&f, "capacity", "  ", None, Some("invalid-input"));
    assert_eq!(
        f.run(&["evidence", "purge-expired", "--project", "demo"])["receipt"]["deleted"],
        1
    );
    db.execute("UPDATE load_evidence SET recorded_at=0", [])
        .unwrap();
    assert_eq!(
        capacity(&f, "demo")["capacity"],
        json!({"active":0, "expired":2, "limit":4096, "remaining":4096, "oldest_expires_at":null})
    );
}

#[test]
fn overflow_rolls_back_a_batch_and_each_project_recovers_its_own_signed_cursor() {
    let f = Fixture::new();
    let demo = Reporter::new(&f, "demo");
    let other = Reporter::new(&f, "other");
    let db = Connection::open(f.dir().join("state/memory.sqlite3")).unwrap();
    let seed = |reporter: &Reporter| {
        let first = reporter.submit(&f, &reporter.sign(1, "first", &[LOAD]), None);
        // One expired row makes the write's cleanup observable on rollback.
        let added = db
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<4095)
             INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,version,
                                       binding_position,kind,recorded_at)
             SELECT scope,printf('%064x',i),producer,memory_id,source_id,version,binding_position,
                    kind,CASE WHEN i=4095 THEN 0 ELSE unixepoch() END
             FROM load_evidence CROSS JOIN n WHERE agent_id=?1",
                [&reporter.agent],
            )
            .unwrap();
        assert_eq!(added, 4095);
        assert_eq!(capacity(&f, reporter.project)["capacity"]["remaining"], 1);
        first["session_ref"].as_str().unwrap().to_owned()
    };
    let first = seed(&demo);
    seed(&other);
    let before = capacity(&f, "demo");
    assert_eq!(before["capacity"]["expired"], 1);
    let batch = demo.sign(2, "second", &[LOAD, READ]);
    demo.submit(&f, &batch, Some("evidence-full"));
    assert_eq!(capacity(&f, "demo"), before);
    assert_eq!(demo.cursor(&f), 1);

    let second = demo.sign(2, "second", &[LOAD]);
    assert_eq!(demo.submit(&f, &second, None)["inserted"], 1);
    let full = capacity(&f, "demo");
    assert_eq!(full["capacity"]["remaining"], 0);
    assert_eq!(full["capacity"]["expired"], 0);
    assert_eq!(capacity(&f, "other")["capacity"]["expired"], 1);
    let mixed = demo.sign(3, "second", &[LOAD, READ]);
    demo.submit(&f, &mixed, Some("evidence-full"));
    assert_eq!(demo.cursor(&f), 2);
    assert_eq!(demo.submit(&f, &second, None)["inserted"], 0);
    assert_eq!(capacity(&f, "demo"), full);

    let last = other.sign(2, "second", &[READ]);
    assert_eq!(other.submit(&f, &last, None)["inserted"], 1);
    assert_eq!(other.cursor(&f), 2);
    let pending = other.sign(3, "third", &[READ]);
    other.submit(&f, &pending, Some("evidence-full"));
    let forget = f.run(&[
        "evidence",
        "forget",
        "--project",
        "demo",
        "--session",
        &first,
    ]);
    assert_eq!(forget["receipt"]["deleted"], 1);
    assert_eq!(demo.submit(&f, &mixed, None)["inserted"], 1);
    assert_eq!(demo.cursor(&f), 3);
    assert_eq!(capacity(&f, "other")["capacity"]["remaining"], 0);

    db.execute(
        "UPDATE load_evidence SET recorded_at=unixepoch()-30*86400
         WHERE agent_id=?1 AND kind='session-loaded'",
        [&other.agent],
    )
    .unwrap();
    let aged = capacity(&f, "other");
    assert_eq!(aged["capacity"]["expired"], 1);
    assert_eq!(aged["capacity"]["remaining"], 1);
    assert_eq!(other.submit(&f, &pending, None)["inserted"], 1);
    assert_eq!(other.cursor(&f), 3);
    let recovered = capacity(&f, "other");
    assert_eq!(recovered["capacity"]["active"], 4096);
    assert_eq!(recovered["capacity"]["expired"], 0);
    assert_eq!(capacity(&f, "demo")["capacity"]["active"], 4096);
}
