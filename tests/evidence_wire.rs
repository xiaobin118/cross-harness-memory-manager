mod common;

use chm::store::{LoadEvidence, SessionReport};
use common::Fixture;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn reports_and_observations_require_named_fields_and_string_labels() {
    let observation = json!({"memory_id":"m","source_id":"s","version":1,
        "binding_position":7,"kind":"tool-read"});
    let report = json!({"schema_version":1,"producer":"external","session_id":"session",
        "observations":[observation]});
    let read = |input: &Value| SessionReport::read(input.to_string().as_bytes()).is_ok();
    let once = |input: &Value| LoadEvidence::read(input.to_string().as_bytes()).is_ok();
    assert!(read(&report));
    assert!(once(
        &json!({"schema_version":1,"observations":[observation]})
    ));
    assert!(!read(&json!([1, "external", "session", [observation]])));
    assert!(!once(&json!([1, [observation]])));
    let mut invalid = report.clone();
    invalid["producer"] = json!({"external":null});
    assert!(!read(&invalid));
    let mut object_kind = observation;
    object_kind["kind"] = json!({"tool-read":null});
    for event in [object_kind, json!(["m", "s", 1, 7, "tool-read"])] {
        let mut invalid = report.clone();
        invalid["observations"][0] = event;
        assert!(!read(&invalid));
        assert!(!once(
            &json!({"schema_version":1,"observations":invalid["observations"]})
        ));
    }
    for field in [r#""kind":"tool-read""#, r#""body":"extra""#] {
        let invalid = report
            .to_string()
            .replace(r#""kind":"#, &format!(r#"{field},"kind":"#));
        assert!(SessionReport::read(invalid.as_bytes()).is_err());
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::new();
    for byte in bytes {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}

#[test]
fn malformed_signed_objects_never_consume_the_sequence() {
    let f = Fixture::new();
    let root = f.register("dsh");
    f.replace("dsh/topic.md", b"synthetic topic");
    f.run(&["scan"]);
    let item = &f.run(&["load-status", "--project", "demo"])["items"][0];
    let key = SigningKey::from_bytes(&[42; 32]);
    let grant = f.run(&[
        "agent",
        "grant",
        "--project",
        "demo",
        "--root",
        &root,
        "--public-key",
        &hex(key.verifying_key().as_bytes()),
    ]);
    let agent = &grant["agent"]["agent_id"];
    let events = json!([{"memory_id":item["memory_id"],"source_id":item["source_id"],
        "version":item["version"],"binding_position":item["binding_position"],"kind":"tool-read"}]);
    let report = json!({"schema_version":1,"producer":"external","session_id":"session",
        "observations":events});
    let payload = json!({"schema_version":1,"project":"demo","agent_id":agent,
        "sequence":1,"report":report});
    let sign = |payload: String| {
        let signature = key.sign(format!("chm-evidence-v1\n{payload}").as_bytes());
        json!({"payload":payload,"signature":hex(&signature.to_bytes())})
    };
    let valid = sign(payload.to_string());
    let mut invalid = payload.clone();
    invalid["report"] = json!([1, "external", "session", events]);
    let lines = [
        json!([valid["payload"], valid["signature"]]),
        sign(json!([1, "demo", agent, 1, report]).to_string()),
        sign(invalid.to_string()),
        sign(
            payload
                .to_string()
                .replace(r#""sequence":1"#, r#""sequence":1,"sequence":1"#),
        ),
        valid,
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(f.dir())
        .args([
            "--state-dir",
            "state",
            "--json",
            "memory",
            "evidence",
            "serve",
            "--project",
            "demo",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for line in &lines {
        writeln!(stdin, "{line}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let replies: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), lines.len());
    for reply in &replies[..lines.len() - 1] {
        assert_eq!(reply["error"], "invalid-input");
    }
    assert_eq!(replies.last().unwrap()["receipt"]["inserted"], 1);
}
