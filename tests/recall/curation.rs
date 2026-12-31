use super::*;

fn token(lab: &Lab) -> String {
    lab.run(&["agent", "curate", "--project", "demo"])["curation"]["policy_token"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn policy_is_project_local_version_checked_and_rejects_concurrent_edits() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard private");
    lab.run(&["scan"]);
    let id = lab.recall("work", "orchard")["items"][0]["memory_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let config = lab.state.join("recall.json");
    let before = token(&lab);
    configure(
        &lab,
        json!([{"project":"other","forget_after_days":5}]),
        json!([{"project":"other","memory_id":"existing","version":1}]),
    );
    let old: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    let request = |expected: &str, edit: &str| {
        lab.cli()
            .args([
                "agent",
                "policy",
                "--project",
                "demo",
                "--expected",
                expected,
                "--edit",
                edit,
            ])
            .output()
            .unwrap()
    };
    assert!(!request(&before, "7").status.success());
    assert!(request(&token(&lab), "7").status.success());
    let current = token(&lab);
    let unchanged = fs::read(&config).unwrap();
    assert!(!request(&current, &format!("pin:{id}@2")).status.success());
    assert_eq!(fs::read(&config).unwrap(), unchanged);
    assert!(request(&current, &format!("pin:{id}@1")).status.success());
    age::revisions(&lab.state, 10);
    assert_eq!(lab.recall("work", "orchard")["status"], "ok");
    assert!(!request(&current, "off").status.success());
    assert!(
        request(&token(&lab), &format!("unpin:{id}@1"))
            .status
            .success()
    );
    assert!(
        lab.recall("work", "orchard")["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(request(&token(&lab), "rank").status.success());
    assert_eq!(lab.recall("work", "orchard")["status"], "ok");
    assert!(request(&token(&lab), "off").status.success());
    let after: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert_eq!(after, old);
    fs::remove_file(&config).unwrap();
    assert!(request(&token(&lab), "30").status.success());
    assert_eq!(lab.recall("work", "orchard")["status"], "unmapped");
    let fresh: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert_eq!(fresh["projects"], json!([]));
    assert_eq!(fresh["global"], json!([]));
    fs::write(&config, b"broken").unwrap();
    assert!(!request(&current, "rank").status.success());
    assert_eq!(fs::read(&config).unwrap(), b"broken");
}

fn configure(lab: &Lab, curation: Value, global: Value) {
    lab.set(json!({"schema_version":1,
        "projects":[{"cwd":lab.dir.join("work"),"project":"demo"},
                    {"cwd":lab.dir.join("other"),"project":"other"}],
        "curation":curation,"global":global}));
}

#[path = "../common/age.rs"]
mod age;

#[test]
fn inactivity_filters_before_limit_and_phrase_fallback_and_preserves_manual_recovery() {
    let lab = Lab::new();
    for n in 0..8 {
        lab.put(&format!("topics/{n}.md"), "orchard release");
    }
    lab.run(&["scan"]);
    age::revisions(&lab.state, 8);
    let old = lab.recall("work", "orchard")["items"][0]["memory_id"].clone();
    lab.put(
        "topics/live.md",
        "orchard current release in active deployment",
    );
    lab.run(&["scan"]);
    configure(
        &lab,
        json!([{"project":"demo","forget_after_days":7}]),
        json!([]),
    );
    for query in ["orchard", "orchard release"] {
        let result = lab.recall("work", query);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert!(
            result["items"][0]["body"]
                .as_str()
                .unwrap()
                .contains("active")
        );
        assert_eq!(result["truncated"], false);
    }
    let report = lab.run(&["agent", "curate", "--project", "demo"]);
    assert!(!report.to_string().contains("orchard"));
    assert_eq!(
        report["curation"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["dormant"] == true)
            .count(),
        8
    );
    let context = lab.run(&[
        "context",
        "--project",
        "demo",
        "--ids",
        old.as_str().unwrap(),
        "--expect-version",
        "1",
        "--require-clean",
    ]);
    assert_eq!(context["items"][0]["body"], "orchard release");
    configure(
        &lab,
        json!([{"project":"demo","forget_after_days":30}]),
        json!([]),
    );
    assert_eq!(
        lab.recall("work", "orchard release")["items"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    lab.config(json!([]));
    assert_eq!(
        lab.recall("work", "orchard release")["items"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
}

#[test]
fn pins_and_inactivity_follow_the_owner_and_version_without_granting_access() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard private");
    lab.run(&["scan"]);
    age::revisions(&lab.state, 30);
    let id = lab.recall("work", "orchard")["items"][0]["memory_id"].clone();
    let grant = json!([{"project":"demo","memory_id":id,"version":1}]);
    configure(
        &lab,
        json!([{"project":"demo","forget_after_days":30}]),
        grant.clone(),
    );
    for dir in ["work", "other"] {
        assert_eq!(lab.recall(dir, "orchard")["status"], "no-match");
    }
    let pin =
        json!([{"project":"demo","forget_after_days":7,"pinned":[{"memory_id":id,"version":1}]}]);
    configure(&lab, pin.clone(), json!([]));
    assert_eq!(lab.recall("work", "orchard")["status"], "ok");
    assert_eq!(lab.recall("other", "orchard")["status"], "no-match");
    configure(&lab, pin, grant);
    assert_eq!(lab.recall("other", "orchard")["status"], "ok");
    lab.put("topics/a.md", "orchard revised");
    lab.run(&["scan"]);
    assert_eq!(lab.recall("work", "orchard")["items"][0]["version"], 2);
    assert_eq!(lab.recall("other", "orchard")["status"], "stale-version");
    age::revisions(&lab.state, 8);
    assert_eq!(lab.recall("work", "orchard")["status"], "no-match");
}

#[test]
fn inactive_policy_is_optional_and_unsafe_windows_fail_closed() {
    let lab = Lab::new();
    lab.put("topics/a.md", "orchard");
    lab.run(&["scan"]);
    fs::remove_file(lab.state.join("recall.json")).unwrap();
    let result = lab.run(&["agent", "curate", "--project", "demo"]);
    assert_eq!(result["curation"]["items"][0]["dormant"], false);
    for rules in [
        json!([{"project":"demo","forget_after_days":0}]),
        json!([{"project":"demo","forget_after_days":31}]),
        json!([{"project":"demo"},{"project":"demo"}]),
    ] {
        configure(&lab, rules, json!([]));
        assert_eq!(lab.recall("work", "orchard")["status"], "invalid-config");
    }
}
