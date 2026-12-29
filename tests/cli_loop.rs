mod common;
use common::Fixture;
use serde_json::{Value, json};

const SOURCE: &str = "dsh/topic.md";
const TARGET: &str = "claude/shared.md";
const A: &[u8] = b"baseline-orchard\r\n";
const B: &[u8] = b"central-granite\n";
const C: &[u8] = b"external-citrine\r\n";

fn scan_source(f: &Fixture, id: &str, memory: &str, version: u64) -> String {
    let scan = f.run(&["scan"]);
    let items = scan["items"].as_array().unwrap();
    let item = items.iter().find(|i| i["source_id"] == id).unwrap();
    assert_eq!(item["memory_id"], memory);
    assert_eq!(item["version"], version);
    item["action"].as_str().unwrap().to_owned()
}

fn check_audit(
    events: &[Value],
    memory: &str,
    conflict: &str,
    take: &str,
    plan: &str,
    receipt: &Value,
) {
    let mut last_position = 0;
    let mut ids = std::collections::HashSet::new();
    for event in events {
        assert_eq!(event["memory_id"], memory);
        assert!(ids.insert(event["event_id"].as_str().unwrap()));
        let position = event["position"].as_u64().unwrap();
        assert!(position > last_position);
        last_position = position;
    }
    let chain: Vec<_> = events
        .iter()
        .filter(|e| e["conflict_id"] == conflict || e["plan_id"] == plan)
        .collect();
    let kinds: Vec<_> = chain.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "conflict",
            "resolve",
            "projection_planned",
            "projection_prepared",
            "projection_observed"
        ]
    );
    assert_eq!(chain[1]["take"], take);
    let correlation = chain[0]["correlation_id"].as_str().unwrap();
    assert!(!correlation.is_empty());
    for event in &chain {
        assert_eq!(event["correlation_id"], correlation);
    }
    for pair in chain.windows(2) {
        assert_eq!(pair[0]["event_id"], pair[1]["causation_id"]);
    }
    let observed = chain.last().unwrap();
    for key in ["operation_id", "changed", "position", "version"] {
        assert_eq!(observed[key], receipt[key]);
    }
}

fn exercise(take: &str, version: u64, expected: &[u8]) {
    let f = Fixture::new();
    f.register("dsh");
    let root = f.register("claude");
    f.replace(SOURCE, A);
    let scan = f.run(&["scan"]);
    let first = &scan["items"][0];
    let source = first["source_id"].as_str().unwrap();
    let memory = first["memory_id"].as_str().unwrap();
    assert_eq!(first["version"], 1);
    let bind = f.run(&[
        "projection",
        "bind",
        memory,
        "--root",
        &root,
        "--path",
        "shared.md",
    ]);
    let binding = bind["binding"]["binding_id"].as_str().unwrap();
    let plan = f.run(&["projection", "plan", binding]);
    let initial = f.run(&["apply", plan["plan"]["plan_id"].as_str().unwrap()]);
    assert_eq!(initial["receipt"]["changed"], true);
    f.expect_bytes(TARGET, A);
    assert_eq!(scan_source(&f, source, memory, 1), "unchanged");

    f.replace(SOURCE, B);
    assert_eq!(scan_source(&f, source, memory, 2), "adopted");
    f.expect_bytes(TARGET, A);
    f.replace(TARGET, C);
    assert_eq!(scan_source(&f, binding, memory, 2), "conflict");
    let list = f.run(&["conflicts", "list"]);
    let conflict = list["conflicts"][0]["conflict_id"].as_str().unwrap();
    let show = f.run(&["conflicts", "show", conflict]);
    assert_eq!(show["conflict"]["memory_id"], memory);
    let token = show["conflict"]["token"].as_str().unwrap();
    let decision = f.run(&[
        "conflicts",
        "resolve",
        conflict,
        "--take",
        take,
        "--expected",
        token,
    ]);
    assert_eq!(decision["receipt"]["version"], version);
    let preview = f.run(&["projection", "plan", binding]);
    assert_eq!(
        preview["plan"]["action"],
        if take == "central" {
            "replace"
        } else {
            "unchanged"
        }
    );
    let plan = preview["plan"]["plan_id"].as_str().unwrap();
    f.expect_bytes(TARGET, C);
    let applied = f.run(&["apply", plan]);
    let receipt = &applied["receipt"];
    assert_eq!(receipt["changed"], take == "central");
    assert_eq!(receipt["version"], version);
    f.expect_bytes(TARGET, expected);
    let recovery = f.run(&["recover"]);
    assert_eq!(recovery["recovery"]["conflicts"], json!([]));
    assert_eq!(recovery["recovery"]["pending_plans"], json!([]));
    let audit = f.run(&["audit"]);
    let rendered = audit.to_string();
    for marker in [
        token,
        "baseline-orchard",
        "central-granite",
        "external-citrine",
        "blob_ref",
        "plaintext_hash",
        "ciphertext_hash",
        "shared.md",
        "topic.md",
    ] {
        assert!(!rendered.contains(marker));
    }
    check_audit(
        audit["events"].as_array().unwrap(),
        memory,
        conflict,
        take,
        plan,
        receipt,
    );

    for _ in 0..2 {
        assert_eq!(scan_source(&f, binding, memory, version), "unchanged");
    }
    assert_eq!(f.run(&["apply", plan]), applied);
    let summary = f.run(&["show", memory])["memory"].clone();
    assert_eq!(summary["version"], version);
    // The selected bytes must also become the searchable central revision.
    let (chosen, rejected) = if take == "central" {
        ("granite", "citrine")
    } else {
        ("citrine", "granite")
    };
    let search = |term| f.run(&["search", term, "--project", "demo"])["memories"].clone();
    assert_eq!(search(chosen), json!([summary]));
    assert_eq!(search(rejected), json!([]));
    assert_eq!(f.run(&["conflicts", "list"])["conflicts"], json!([]));
    assert_eq!(f.run(&["audit"]), audit);
    f.expect_bytes(TARGET, expected);
    f.expect_bytes(SOURCE, B);

    if take == "central" {
        let undo = f.run(&["undo", receipt["operation_id"].as_str().unwrap()]);
        f.expect_bytes(TARGET, B);
        let reverse = undo["plan"]["plan_id"].as_str().unwrap();
        assert_eq!(f.run(&["apply", reverse])["receipt"]["changed"], true);
        f.expect_bytes(TARGET, C);
        assert_eq!(f.run(&["show", memory])["memory"]["version"], version);
    }
}

#[test]
fn central_writes_once_and_can_restore_the_exact_external_bytes() {
    exercise("central", 2, B);
}

#[test]
fn source_adopts_the_external_edit_without_rewriting_it() {
    exercise("source", 3, C);
}
