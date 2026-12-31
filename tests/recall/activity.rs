use super::*;
use std::process::Stdio;

fn submit(lab: &Lab, args: &[&str], data: &Value, success: bool) -> Value {
    let mut p = lab
        .cli()
        .arg("activity")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(data.to_string().as_bytes())
        .unwrap();
    let out = p.wait_with_output().unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap()
}
#[test]
fn scoped_activity_and_immutable_assessment_are_independent_of_load_evidence() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard private fixture");
    lab.run(&["scan"]);
    let list = |project| lab.run(&["activity", "list", "--project", project])["items"].clone();
    assert_eq!(list("demo"), json!([]));
    let x = &lab.recall("work", "orchard")["items"][0];
    let item = json!({"memory_id":x["memory_id"],"source_id":x["source_id"],"version":1,"scope":"project","harness":"dsh","level":"body"});
    let mut report = json!({"consumer":"claude","status":"ok","items":[item]});
    let record = |data: &Value, valid| submit(&lab, &["record", "--cwd", "work"], data, valid);
    let task = record(&report, true)["task"]["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(list("other"), json!([]));
    assert_eq!(list("demo")[0]["consumer"], "claude");
    assert!(!list("demo").to_string().contains("private"));
    let observe = |data: &Value, valid| {
        submit(
            &lab,
            &["observe", "--task", &task, "--project", "demo"],
            data,
            valid,
        )
    };
    report["consumer"] = json!("codex");
    observe(&report, false);
    assert_eq!(list("demo")[0]["request_observed"], false);
    report["consumer"] = json!("claude");
    observe(&report, true);
    assert_eq!(list("demo")[0]["request_observed"], true);
    assert!(list("demo")[0]["assessment"].is_null());
    let mut evaluation = json!({"observed":true,"adoption":[{"memory_id":x["memory_id"],"source_id":x["source_id"],"version":1,"verdict":"matched"}],"outcome":"mismatch","attempts":2});
    let assess = |project: &str, data: &Value, valid| {
        submit(
            &lab,
            &["assess", "--task", &task, "--project", project],
            data,
            valid,
        )
    };
    assess("other", &evaluation, false);
    evaluation["observed"] = json!(false);
    assess("demo", &evaluation, false);
    evaluation["observed"] = json!(true);
    evaluation["adoption"][0]["version"] = json!(2);
    assess("demo", &evaluation, false);
    evaluation["adoption"][0]["version"] = json!(1);
    assess("demo", &evaluation, true);
    assess("demo", &evaluation, true);
    assert_eq!(list("demo")[0]["assessment"], evaluation);
    evaluation["outcome"] = json!("accepted");
    assess("demo", &evaluation, false);
    assert_eq!(
        lab.run(&["evidence", "list", "--project", "demo"])["items"],
        json!([])
    );
    report["items"][0]["body"] = json!("forbidden");
    record(&report, false);
    report["items"][0] = item.clone();
    report["items"][0]["harness"] = json!("codex");
    record(&report, false);
    report["items"][0] = item;
    submit(&lab, &["record", "--cwd", "other"], &report, false);
    lab.put("topics/a.md", "orchard v2");
    lab.run(&["scan"]);
    record(&report, false);
    assert_eq!(list("demo").as_array().unwrap().len(), 1);
    lab.run(&["activity", "forget", "--project", "demo", "--task", &task]);
    assert_eq!(list("demo"), json!([]));
}

#[test]
fn missing_history_is_read_only_and_retention_is_bounded_per_project() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard");
    lab.run(&["scan"]);
    let list = |project| lab.run(&["activity", "list", "--project", project])["items"].clone();
    let db = rusqlite::Connection::open(lab.state.join("memory.sqlite3")).unwrap();
    assert_eq!(list("demo"), json!([]));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='task_activity'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    let report = json!({"consumer":"dsh","status":"no-match","items":[]});
    let record = |cwd| submit(&lab, &["record", "--cwd", cwd], &report, true);
    record("other");
    let first = record("work")["task"]["task_id"].clone();
    db.execute(
        "UPDATE task_activity SET recorded_at=unixepoch('now','-31 days') WHERE task_id=?1",
        [first.as_str().unwrap()],
    )
    .unwrap();
    assert_eq!(list("demo"), json!([]));
    record("work");
    assert_eq!(
        db.query_row("SELECT count(*) FROM task_activity", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    let id = list("demo")[0]["task_id"].as_str().unwrap().to_owned();
    db.execute(
        "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<255)
         INSERT INTO task_activity(task_id,scope,capture)
         SELECT printf('%032x',n),scope,capture FROM ids,task_activity WHERE task_id=?1",
        [&id],
    )
    .unwrap();
    record("work");
    let tasks = list("demo");
    assert_eq!(tasks.as_array().unwrap().len(), 256);
    assert!(
        !tasks
            .as_array()
            .unwrap()
            .iter()
            .any(|task| task["task_id"] == id)
    );
    assert_eq!(list("other").as_array().unwrap().len(), 1);
    let failed = lab
        .cli()
        .args(["activity", "record", "--cwd", "work", "--key-stdin"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!failed.status.success());
}
