use super::*;
use std::process::{Child, Output};

const HINT: &str = "已完成矩阵乘法练习";
const CORRECTION: &str = "只看过一个示例";

fn fixture() -> (Lab, Value) {
    let lab = Lab::new();
    lab.put("topics/math.md", "matrix privatebody");
    lab.run(&["scan"]);
    let memory = &lab.recall("work", "matrix")["items"][0];
    let set = json!({"action":"set", "memory_id":memory["memory_id"], "version":1,
        "kind":"knowledge", "evidence":"practice", "topics":["attention"], "hint":HINT});
    (lab, set)
}

fn start(lab: &Lab, request: &Value, token: Option<&str>) -> Child {
    let mut cmd = lab.cli();
    cmd.args(["agent", "cards", "--project", "demo", "--edit-stdin"]);
    if let Some(token) = token {
        cmd.args(["--apply", token]);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    child
}

fn check_output(result: &Output) {
    let stderr = String::from_utf8_lossy(&result.stderr);
    let stdout = String::from_utf8_lossy(&result.stdout);
    for marker in [HINT, CORRECTION, "privatebody", "sealedmarker"] {
        assert!(!stderr.contains(marker));
        if !result.status.success() {
            assert!(!stdout.contains(marker));
        }
    }
    assert!(!stdout.contains("privatebody"));
    assert!(!stdout.contains("sealedmarker"));
}

fn finish(child: Child) -> Output {
    let result = child.wait_with_output().unwrap();
    check_output(&result);
    result
}

fn routes(lab: &Lab) -> Vec<u8> {
    fs::read(lab.state.join("recall.json")).unwrap()
}

fn edit(lab: &Lab, request: &Value, token: Option<&str>) -> Value {
    let old = routes(lab);
    let result = finish(start(lab, request, token));
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let response: Value = serde_json::from_slice(&result.stdout).unwrap();
    let view = &response["cards"];
    assert_eq!(view["applied"], token.is_some());
    if token.is_none() {
        assert_eq!(old, routes(lab));
        assert!(view["token"].is_string());
    }
    view.clone()
}

fn token(preview: &Value) -> Option<&str> {
    Some(preview["token"].as_str().unwrap())
}

fn reject(lab: &Lab, request: &Value, token: Option<&str>) {
    let old = routes(lab);
    let result = finish(start(lab, request, token));
    assert!(!result.status.success());
    assert_eq!(old, routes(lab));
}

fn list(lab: &Lab, project: &str) -> Value {
    let response = lab.run(&["agent", "cards", "--project", project]);
    for marker in [HINT, CORRECTION, "privatebody", "hint"] {
        assert!(!response.to_string().contains(marker));
    }
    response["cards"]["items"].clone()
}

#[test]
fn explicit_review_supports_correction_and_removal_without_disclosing_old_hints() {
    let (lab, mut request) = fixture();
    let log = lab.run(&["audit"]);
    let view = edit(&lab, &request, None);
    assert_eq!(view["global"], false);
    assert_eq!(view.get("before"), Some(&Value::Null));
    for field in ["memory_id", "version", "kind", "evidence", "topics", "hint"] {
        assert_eq!(view["after"][field], request[field]);
    }
    assert_eq!(list(&lab, "demo"), json!([]));
    edit(&lab, &request, token(&view));
    reject(&lab, &request, token(&view));
    let items = list(&lab, "demo");
    assert_eq!(items.as_array().unwrap().len(), 1);
    for field in ["memory_id", "version", "kind", "evidence", "topics"] {
        assert_eq!(items[0][field], request[field]);
    }
    assert_eq!(items[0]["global"], false);
    assert_eq!(list(&lab, "other"), json!([]));

    request["hint"] = json!(CORRECTION);
    request["evidence"] = json!("user");
    let view = edit(&lab, &request, None);
    assert_eq!(view["before"]["evidence"], "practice");
    assert!(view["before"].get("hint").is_none());
    assert!(!view.to_string().contains(HINT));
    assert_eq!(view["after"]["hint"], CORRECTION);
    edit(&lab, &request, token(&view));
    let items = list(&lab, "demo");
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0]["evidence"], "user");

    let remove = json!({"action":"remove","memory_id":request["memory_id"],"version":1});
    let view = edit(&lab, &remove, None);
    assert_eq!(view.get("after"), Some(&Value::Null));
    assert!(!view.to_string().contains(CORRECTION));
    assert_eq!(view["before"]["memory_id"], request["memory_id"]);
    edit(&lab, &remove, token(&view));
    assert_eq!(list(&lab, "demo"), json!([]));
    assert_eq!(lab.run(&["audit"]), log);
}

fn show(lab: &Lab, project: &str, request: &Value, allowed: bool) -> Value {
    let selector = format!(
        "{}@{}",
        request["memory_id"].as_str().unwrap(),
        request["version"]
    );
    let result = lab
        .cli()
        .args(["agent", "cards", "--project", project, "--show", &selector])
        .output()
        .unwrap();
    assert_eq!(
        result.status.success(),
        allowed,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    check_output(&result);
    if allowed {
        let response: Value = serde_json::from_slice(&result.stdout).unwrap();
        response["cards"].clone()
    } else {
        Value::Null
    }
}

#[test]
fn show_requires_an_approved_current_version_owned_by_the_selected_project() {
    let (lab, mut request) = fixture();
    show(&lab, "demo", &request, false);
    let view = edit(&lab, &request, None);
    edit(&lab, &request, token(&view));
    let shown = show(&lab, "demo", &request, true);
    assert_eq!(shown["card"]["hint"], HINT);
    assert_eq!(shown["harness"], "dsh");
    assert_eq!(
        shown["source_id"],
        lab.recall("work", "matrix")["items"][0]["source_id"]
    );
    show(&lab, "other", &request, false);
    request["version"] = json!(2);
    show(&lab, "demo", &request, false);
    reject(&lab, &request, None);
    request["version"] = json!(1);
    request["hint"] = json!(CORRECTION);
    let pending = edit(&lab, &request, None);
    lab.put("topics/math.md", "matrix revised");
    lab.run(&["scan"]);
    reject(&lab, &request, token(&pending));
    reject(&lab, &request, None);
    show(&lab, "demo", &request, false);
    let remove = json!({"action":"remove","memory_id":request["memory_id"],"version":1});
    let view = edit(&lab, &remove, None);
    edit(&lab, &remove, token(&view));
    assert_eq!(list(&lab, "demo"), json!([]));
}

#[test]
fn grant_change_invalidates_preview_and_card_removal_does_not_rewrite_grants() {
    let (lab, request) = fixture();
    let view = edit(&lab, &request, None);
    let grants = json!([{"project":"demo","memory_id":request["memory_id"],"version":1}]);
    lab.config(grants.clone());
    reject(&lab, &request, token(&view));
    let shared = edit(&lab, &request, None);
    assert_eq!(shared["global"], true);
    lab.config(json!([]));
    reject(&lab, &request, token(&shared));
    lab.config(grants.clone());
    let shared = edit(&lab, &request, None);
    edit(&lab, &request, token(&shared));
    assert_eq!(list(&lab, "demo")[0]["global"], true);
    assert_eq!(list(&lab, "other"), json!([]));
    show(&lab, "other", &request, false);
    let remove = json!({"action":"remove","memory_id":request["memory_id"],"version":1});
    let preview = edit(&lab, &remove, None);
    edit(&lab, &remove, token(&preview));
    let config: Value = serde_json::from_slice(&routes(&lab)).unwrap();
    assert_eq!(config["global"], grants);
    assert_eq!(
        lab.recall("other", "matrix")["items"][0]["body"],
        "matrix privatebody"
    );
}

#[test]
fn rejected_requests_never_echo_private_hints_or_modify_routes() {
    let (lab, request) = fixture();
    lab.put("foreign/math.md", "foreign privatebody");
    lab.run(&["scan"]);
    let foreign = lab.recall("other", "foreign");
    for (field, value) in [
        ("project", json!("other")),
        ("memory_id", foreign["items"][0]["memory_id"].clone()),
        ("version", json!(0)),
        ("kind", json!("preference")),
        ("topics", json!([])),
        ("hint", json!("api_key=sealedmarker")),
        ("hint", json!("字".repeat(129))),
        ("hint", json!("多行\n提示")),
        ("action", json!("remove")),
    ] {
        let mut invalid = request.clone();
        invalid[field] = value;
        reject(&lab, &invalid, None);
    }
    let view = edit(&lab, &request, None);
    let mut altered = request.clone();
    altered["hint"] = json!(CORRECTION);
    reject(&lab, &altered, token(&view));
    reject(&lab, &request, Some("forged"));
    assert_eq!(list(&lab, "demo"), json!([]));
}

#[test]
fn conflicting_concurrent_edits_only_commit_one_reviewed_candidate() {
    let (lab, one) = fixture();
    let mut two = one.clone();
    two["hint"] = json!(CORRECTION);
    let first = edit(&lab, &one, None);
    let second = edit(&lab, &two, None);
    let a = start(&lab, &one, token(&first));
    let b = start(&lab, &two, token(&second));
    let applied = finish(a).status.success();
    assert_ne!(applied, finish(b).status.success());
    assert_eq!(list(&lab, "demo").as_array().unwrap().len(), 1);
    let shown = show(&lab, "demo", &one, true);
    assert_eq!(
        shown["card"]["hint"],
        if applied { HINT } else { CORRECTION }
    );
}

#[test]
fn unchanged_version_does_not_hide_a_new_binding_observation() {
    use chm::{
        reconcile::open_vault,
        store::{Decision, DecisionBatch, Store},
    };
    let (lab, request) = fixture();
    let view = edit(&lab, &request, None);
    let source = lab.recall("work", "matrix")["items"][0]["source_id"].clone();
    let id = request["memory_id"].as_str().unwrap();
    {
        let vault = open_vault(&lab.state).unwrap();
        let mut store = Store::open(&lab.state.join("memory.sqlite3"), &vault).unwrap();
        let observation = Decision::Observe {
            source_id: serde_json::from_value(source).unwrap(),
            body: store.head(id).unwrap().unwrap().body,
        };
        store
            .commit(
                Some(1),
                DecisionBatch::new("observe-again", id, "demo", observation),
            )
            .unwrap();
    }
    reject(&lab, &request, token(&view));
    let refreshed = edit(&lab, &request, None);
    edit(&lab, &request, token(&refreshed));
}

#[test]
fn dirty_capture_and_sealed_replacement_block_show_and_edit() {
    let (lab, mut request) = fixture();
    let view = edit(&lab, &request, None);
    edit(&lab, &request, token(&view));
    request["hint"] = json!(CORRECTION);
    let pending = edit(&lab, &request, None);
    lab.put("topics/math.md", "api_key=sealedmarker");
    assert!(!lab.cli().arg("scan").output().unwrap().status.success());
    show(&lab, "demo", &request, false);
    reject(&lab, &request, token(&pending));
    let mut child = lab
        .cli()
        .args(["scan", "--key-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&[27; 32]).unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    show(&lab, "demo", &request, false);
    request["version"] = json!(2);
    reject(&lab, &request, None);
    show(&lab, "demo", &request, false);
}

#[test]
fn review_requires_an_existing_library_and_one_explicit_mode() {
    let mut lab = Lab::new();
    lab.state = lab.dir.join("absent");
    let result = lab
        .cli()
        .args(["agent", "cards", "--project", "demo"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!lab.state.exists());

    let (lab, request) = fixture();
    let selector = format!("{}@1", request["memory_id"].as_str().unwrap());
    let old = routes(&lab);
    for args in [
        &["--apply", "unused"][..],
        &["--show", &selector, "--edit-stdin"],
        &["--show", &selector, "--apply", "unused"],
        &["--edit-stdin", "--key-stdin"],
        &["--edit-stdin"],
    ] {
        let result = lab
            .cli()
            .args(["agent", "cards", "--project", "demo"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!result.status.success(), "{args:?}");
        assert!(result.stdout.is_empty());
    }
    assert_eq!(routes(&lab), old);
}

#[test]
fn review_does_not_follow_a_linked_library_or_migrate_an_old_one() {
    let (mut lab, _) = fixture();
    let state = lab.state.clone();
    let alias = lab.dir.join("linked-library");
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&state, &alias).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&state, &alias).unwrap();
    let args = ["agent", "cards", "--project", "demo"];
    lab.state = alias;
    assert!(!lab.cli().args(args).output().unwrap().status.success());
    lab.state = state;
    let db = rusqlite::Connection::open(lab.state.join("memory.sqlite3")).unwrap();
    db.pragma_update(None, "user_version", 6).unwrap();
    assert!(!lab.cli().args(args).output().unwrap().status.success());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        6
    );
}

#[test]
fn legacy_sensitive_hint_stays_hidden_but_can_be_removed() {
    let (lab, mut request) = fixture();
    request.as_object_mut().unwrap().remove("action");
    request["project"] = json!("demo");
    request["hint"] = json!("api_key=sealedmarker");
    let mut config: Value = serde_json::from_slice(&routes(&lab)).unwrap();
    config["codex_cards"] = json!([request]);
    lab.set(config);
    let view = lab.run(&[
        "recall",
        "--cwd",
        lab.dir.join("work").to_str().unwrap(),
        "--layered-codex",
        "--query",
        "教我 Self-Attention",
    ]);
    assert_eq!(view["items"], json!([]));
    show(&lab, "demo", &request, false);
    let remove = json!({"action":"remove","memory_id":request["memory_id"],"version":1});
    let preview = edit(&lab, &remove, None);
    edit(&lab, &remove, token(&preview));
    assert_eq!(list(&lab, "demo"), json!([]));
}

#[test]
fn input_limit_rejects_an_otherwise_valid_edit_with_excess_padding() {
    let (lab, request) = fixture();
    for size in [4096, 4097] {
        let mut bytes = request.to_string().into_bytes();
        bytes.resize(size, b' ');
        let mut child = lab
            .cli()
            .args(["agent", "cards", "--project", "demo", "--edit-stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        assert_eq!(finish(child).status.success(), size == 4096);
    }
    assert_eq!(list(&lab, "demo"), json!([]));
}

#[test]
fn restoring_v1_and_forking_v2_invalidates_the_other_forks_preview_and_ticket() {
    fn copy_state(from: &std::path::Path, to: &std::path::Path) {
        fs::create_dir(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_state(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }

    let (lab, mut request) = fixture();
    request["version"] = json!(2);
    // All CLI processes have exited. Save the complete v1 state, including ingress.
    let backup = lab.dir.join("v1");
    copy_state(&lab.state, &backup);
    let fork = |text: &str| {
        lab.put("topics/math.md", text);
        lab.run(&["scan"]);
        let current = lab.recall("work", "matrix");
        assert_eq!(current["items"][0]["body"], text);
        assert_eq!(current["items"][0]["memory_id"], request["memory_id"]);
        assert_eq!(current["items"][0]["version"], 2);
        let db = rusqlite::Connection::open(lab.state.join("memory.sqlite3")).unwrap();
        let binding: (String, i64) = db
            .query_row("SELECT source_id,position FROM bindings", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        (binding, edit(&lab, &request, None))
    };
    let cwd = lab.dir.join("work");
    let recall = |args: &[&str]| {
        let mut command = vec!["recall", "--cwd", cwd.to_str().unwrap()];
        command.extend_from_slice(args);
        lab.run(&command)
    };
    let (first_binding, first) = fork("matrix practice");
    edit(&lab, &request, token(&first));
    let hints = recall(&["--layered-codex", "--query", "教我 Self-Attention"]);
    let old = hints["items"][0]["ticket"].as_str().unwrap();
    assert_eq!(
        recall(&["--expand-codex", old])["items"][0]["body"],
        "matrix practice"
    );

    fs::rename(&lab.state, lab.dir.join("first-fork")).unwrap();
    fs::rename(backup, &lab.state).unwrap();
    let (second_binding, second) = fork("matrix introduction");
    assert_eq!(first_binding, second_binding);
    reject(&lab, &request, token(&first));
    edit(&lab, &request, token(&second));
    assert_eq!(recall(&["--expand-codex", old])["items"], json!([]));
}

#[test]
fn card_review_never_recreates_missing_lock_files() {
    for name in ["roots.lock", "ingress.lock"] {
        let (lab, mut request) = fixture();
        let view = edit(&lab, &request, None);
        edit(&lab, &request, token(&view));
        request["hint"] = json!(CORRECTION);
        let pending = edit(&lab, &request, None);
        let path = lab.state.join(name);
        fs::remove_file(&path).unwrap();
        let result = lab
            .cli()
            .args(["agent", "cards", "--project", "demo"])
            .output()
            .unwrap();
        check_output(&result);
        if name == "roots.lock" {
            assert!(!result.status.success());
        }
        assert!(!path.exists(), "list created {name}");
        show(&lab, "demo", &request, false);
        assert!(!path.exists(), "show created {name}");
        reject(&lab, &request, None);
        assert!(!path.exists(), "preview created {name}");
        reject(&lab, &request, token(&pending));
        assert!(!path.exists(), "apply created {name}");
    }
}

fn profile(lab: &Lab, cwd: &str, query: &str) -> Value {
    lab.run(&["recall", "--profile", "--cwd", cwd, "--query", query])
}

fn commit_card(lab: &Lab, request: &Value) {
    let view = edit(lab, request, None);
    edit(lab, request, token(&view));
}

#[test]
fn target_grants_are_hint_only_and_invalidated_by_card_or_source_edits() {
    let (lab, mut card) = fixture();
    card["topics"] = json!(["#数学", "attention"]);
    commit_card(&lab, &card);
    let grant =
        json!({"action":"share","memory_id":card["memory_id"],"version":1,"target":"other"});
    let prompt = "#数学 复习";
    assert_eq!(profile(&lab, "other", prompt)["status"], "no-match");
    commit_card(&lab, &grant);
    let view = profile(&lab, "other", prompt);
    assert_eq!(view["items"][0]["hint"], HINT);
    for secret in ["privatebody", "ticket", "body", "demo"] {
        assert!(!view.to_string().contains(secret));
    }
    assert_eq!(lab.recall("other", "matrix")["items"], json!([]));
    assert_eq!(profile(&lab, "other", "#数学 #other")["items"], json!([]));
    assert_eq!(profile(&lab, "other", "#数学 禁用记忆")["items"], json!([]));
    assert_eq!(
        lab.run(&[
            "recall",
            "--layered-codex",
            "--cwd",
            "other",
            "--query",
            "教我 Self-Attention"
        ])["items"],
        json!([])
    );
    let catalog = lab.run(&["catalog", "--project", "demo"]);
    assert_eq!(catalog["items"][0]["kind"], "knowledge");
    assert_eq!(catalog["items"][0]["sources"][0]["role"], "dsh-topic");
    assert_eq!(catalog["items"][0]["hint_targets"], json!(["other"]));
    assert!(!catalog.to_string().contains(HINT));
    card["hint"] = json!(CORRECTION);
    commit_card(&lab, &card);
    assert_eq!(profile(&lab, "other", prompt)["items"], json!([]));
    commit_card(&lab, &grant);
    assert_eq!(
        profile(&lab, "other", prompt)["items"][0]["hint"],
        CORRECTION
    );
    lab.put("topics/math.md", "unapproved source v2");
    lab.run(&["scan"]);
    assert_eq!(profile(&lab, "other", prompt)["items"], json!([]));
    let mut revoke = grant;
    revoke["action"] = json!("unshare");
    commit_card(&lab, &revoke);
    assert_eq!(list(&lab, "demo")[0]["targets"], json!([]));
}

#[test]
fn catalog_preserves_native_classification_without_promoting_it_to_a_preference() {
    let lab = Lab::new();
    lab.run(&[
        "root",
        "add",
        "--path",
        "unmapped",
        "--project",
        "demo",
        "--harness",
        "claude",
        "--claude-native",
    ]);
    lab.put(
        "unmapped/rules.md",
        "---\ntype: feedback\n---\norchard privatebody",
    );
    lab.run(&["scan"]);
    let catalog = lab.run(&["catalog", "--project", "demo"]);
    let item = &catalog["items"][0];
    assert_eq!(item["native_type"], "feedback");
    assert_eq!(item["sources"][0]["role"], "claude-topic");
    assert!(item["kind"].is_null());
    assert!(!catalog.to_string().contains("privatebody"));
    let card = json!({"action":"set","memory_id":item["memory_id"],"version":1,
        "topics":["#orchard"],"kind":"preference","evidence":"user","hint":"Follow local convention"});
    commit_card(&lab, &card);
    assert_eq!(
        profile(&lab, "work", "#orchard")["items"][0]["harness"],
        "claude"
    );
    assert_eq!(
        profile(&lab, "work", "#orchard 请用英文简短回答")["items"],
        json!([])
    );
}
