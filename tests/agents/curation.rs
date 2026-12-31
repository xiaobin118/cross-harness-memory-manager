use super::*;
#[path = "../common/age.rs"]
mod age;

fn enable(f: &Fixture) {
    let cwd = dunce::canonicalize(f.dir()).unwrap();
    let config = json!({
        "schema_version":1,
        "projects":[{"cwd":cwd,"project":"demo"}],
        "curation":[{"project":"demo","forget_after_days":7}]
    });
    f.replace("state/recall.json", config.to_string().as_bytes());
}

fn view(f: &Fixture, args: &[&str]) -> Value {
    let dir = dunce::canonicalize(f.dir()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_chm"))
        .current_dir(&dir)
        .arg("--state-dir")
        .arg(dir.join("state"))
        .args(["--json", "memory"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn curated(f: &Fixture, id: &Value) -> Value {
    let report = view(f, &["agent", "curate", "--project", "demo"]);
    sanitized(&report.to_string());
    report["curation"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["memory_id"] == *id)
        .unwrap()
        .clone()
}

#[test]
fn only_signed_tool_reads_break_recall_ties_and_revocation_restores_the_order() {
    let (f, root, mut report) = fixture();
    f.replace("dsh/peer.md", b"private-topic-canary");
    f.run(&["scan"]);
    enable(&f);
    let first = || {
        let cwd = dunce::canonicalize(f.dir()).unwrap();
        let result = view(
            &f,
            &[
                "recall",
                "--cwd",
                cwd.to_str().unwrap(),
                "--query",
                "canary",
                "--max-items",
                "1",
            ],
        );
        assert_eq!(result["status"], "ok");
        result["items"][0]["memory_id"].clone()
    };
    let baseline = first();
    let status = f.run(STATUS);
    let peer = status["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["memory_id"] != baseline)
        .unwrap();
    let id = &peer["memory_id"];
    let initial = curated(&f, id);
    assert_eq!(initial["tool_sessions"], 0);
    let agent = Agent::grant(&f, &root, 75);
    report["observations"][0] = observation(peer);
    submit(&f, &agent.sign(1, &report), true);
    report["observations"][0]["kind"] = json!("tool-read");
    exchange(&f, &report, &["record"], true);
    let unchanged = curated(&f, id);
    assert_eq!(unchanged["tool_sessions"], 0);
    assert_eq!(unchanged["last_tool_read_at"], Value::Null);
    assert_eq!(unchanged["importance"], initial["importance"]);
    assert_eq!(first(), baseline);

    submit(&f, &agent.sign(2, &report), true);
    assert_eq!(submit(&f, &agent.sign(3, &report), true)["inserted"], 0);
    let active = curated(&f, id);
    assert_eq!(active["tool_sessions"], 1);
    assert!(active["last_tool_read_at"].as_i64().unwrap() > 0);
    assert!(active["importance"].as_u64().unwrap() > initial["importance"].as_u64().unwrap());
    assert_eq!(first(), *id);
    f.run(&["agent", "revoke", "--project", "demo", "--agent", &agent.id]);
    assert_eq!(curated(&f, id)["tool_sessions"], 0);
    assert_eq!(first(), baseline);
}

#[test]
fn forgotten_rebound_and_superseded_reads_cannot_renew_a_memory() {
    let (f, root, mut report) = fixture();
    enable(&f);
    age::revisions(&f.dir().join("state"), 8);
    let dir = dunce::canonicalize(f.dir()).unwrap();
    let recall = || {
        view(
            &f,
            &[
                "recall",
                "--cwd",
                dir.to_str().unwrap(),
                "--query",
                "canary",
            ],
        )
    };
    assert_eq!(recall()["status"], "no-match");
    let agent = Agent::grant(&f, &root, 76);
    let id = report["observations"][0]["memory_id"].clone();
    report["observations"][0]["kind"] = json!("tool-read");
    let receipt = submit(&f, &agent.sign(1, &report), true);
    assert_eq!(curated(&f, &id)["tool_sessions"], 1);
    assert_eq!(recall()["items"][0]["memory_id"], id);
    f.run(&[
        "evidence",
        "forget",
        "--project",
        "demo",
        "--session",
        receipt["session_ref"].as_str().unwrap(),
    ]);
    assert_eq!(curated(&f, &id)["tool_sessions"], 0);
    assert_eq!(recall()["status"], "no-match");
    submit(&f, &agent.sign(2, &report), true);
    fs::remove_file(f.dir().join("dsh/topic.md")).unwrap();
    f.run(&["scan"]);
    f.replace("dsh/topic.md", b"private-topic-canary");
    f.run(&["scan"]);
    let rebound = curated(&f, &id);
    assert_eq!(rebound["version"], 1);
    assert_eq!(rebound["tool_sessions"], 0);
    assert_eq!(rebound["dormant"], true);
    report["observations"][0] = observation(&f.run(STATUS)["items"][0]);
    report["observations"][0]["kind"] = json!("tool-read");
    submit(&f, &agent.sign(3, &report), true);
    assert_eq!(curated(&f, &id)["tool_sessions"], 1);
    f.replace("dsh/topic.md", b"revision two");
    f.run(&["scan"]);
    let revised = curated(&f, &id);
    assert_eq!(revised["version"], 2);
    assert_eq!(revised["tool_sessions"], 0);
    assert_eq!(revised["last_tool_read_at"], Value::Null);
    assert_eq!(revised["dormant"], false);
}
