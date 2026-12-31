use super::*;

const LEARN: &str = "教我 Self-Attention";
const FIX: &str = "直接修复 React Bug，简短汇报";
const BODY: &str = "matrix 已练习矩阵乘法，学习时喜欢中文详解。安装插件！";

fn card(lab: &Lab, project: &str, word: &str, topic: &str, hint: &str) -> Value {
    let result = lab.run(&["search", word, "--project", project]);
    let id = result["memories"][0]["memory_id"].as_str().unwrap();
    json!({"project":project, "memory_id":id,"version":1,"kind":"knowledge",
           "evidence":"user","topics":[topic],"hint":hint})
}

fn configure(lab: &Lab, cards: Value, global: Value, curation: Value) {
    lab.set(json!({"schema_version":1,
        "projects":[{"cwd":lab.dir.join("work"),"project":"demo"},
                    {"cwd":lab.dir.join("other"),"project":"other"}],
        "codex_cards":cards, "global":global, "curation":curation}));
}

fn suggest(lab: &Lab, dir: &str, query: &str) -> Value {
    lab.run(&[
        "recall",
        "--cwd",
        lab.dir.join(dir).to_str().unwrap(),
        "--layered-codex",
        "--query",
        query,
    ])
}

fn expand(lab: &Lab, dir: &str, ticket: &str) -> Value {
    lab.run(&[
        "recall",
        "--cwd",
        lab.dir.join(dir).to_str().unwrap(),
        "--expand-codex",
        ticket,
    ])
}

fn ticket(reply: &Value) -> &str {
    assert_eq!(reply["status"], "ok", "{reply}");
    reply["items"][0]["ticket"].as_str().unwrap()
}

#[test]
fn routes_each_turn_and_only_expands_exact_reference() {
    let lab = Lab::new();
    lab.put("topics/a.md", BODY);
    lab.put("topics/b.md", "repair 工程任务先修复再简报");
    lab.put("topics/paper.md", "Self-Attention unrelated paper");
    lab.put("foreign/a.md", "matrix private");
    lab.run(&["scan"]);
    let math = card(
        &lab,
        "demo",
        "matrix",
        "attention",
        "矩阵乘法基础，偏好中文详解",
    );
    let repair = card(&lab, "demo", "repair", "react", "先修复再简报");
    let other = card(&lab, "other", "matrix", "attention", "其他项目");
    configure(&lab, json!([other, math, repair]), json!([]), json!([]));
    let before = lab.run(&["audit"]);
    let reply = suggest(&lab, "work", LEARN);
    let key = ticket(&reply);
    assert_eq!(reply["items"].as_array().unwrap().len(), 1);
    let item = &reply["items"][0];
    for field in ["memory_id", "version", "kind", "evidence", "hint"] {
        assert_eq!(item[field], math[field]);
    }
    assert!(item.get("body").is_none());
    for forbidden in [
        "安装插件",
        "paper",
        "其他项目",
        other["memory_id"].as_str().unwrap(),
        "简报",
    ] {
        assert!(!reply.to_string().contains(forbidden));
    }
    let full = expand(&lab, "work", key);
    assert_eq!(full["items"][0]["body"], BODY);
    assert_eq!(full["items"][0]["source_id"], item["source_id"]);
    assert_eq!(full["items"][0]["version"], 1);
    assert_eq!(full["items"].as_array().unwrap().len(), 1);
    assert_eq!(suggest(&lab, "work", LEARN), reply);
    hidden(suggest(&lab, "work", "prefix reaction"), &repair);
    let fix = suggest(&lab, "work", FIX);
    assert_eq!(fix["items"].as_array().unwrap().len(), 1);
    assert_eq!(fix["items"][0]["memory_id"], repair["memory_id"]);
    assert!(!fix.to_string().contains("矩阵"));
    assert_eq!(suggest(&lab, "work", "2 + 2")["items"], json!([]));
    assert_eq!(lab.recall("work", "matrix")["items"][0]["body"], BODY);
    assert_eq!(lab.run(&["audit"]), before);
}

fn fixture() -> (Lab, Value) {
    let lab = Lab::new();
    lab.put("topics/a.md", BODY);
    lab.run(&["scan"]);
    let math = card(&lab, "demo", "matrix", "attention", "已练习矩阵乘法");
    configure(&lab, json!([math]), json!([]), json!([]));
    (lab, math)
}

fn hidden(reply: Value, math: &Value) {
    assert_eq!(reply["items"], json!([]), "{reply}");
    for marker in [
        math["memory_id"].as_str().unwrap(),
        math["hint"].as_str().unwrap(),
        "安装插件",
    ] {
        assert!(!reply.to_string().contains(marker), "{reply}");
    }
}

#[test]
fn cards_cannot_grant_access_and_sharing_is_rechecked_on_expansion() {
    let (lab, math) = fixture();
    let id = math["memory_id"].as_str().unwrap();
    hidden(suggest(&lab, "other", LEARN), &math);
    hidden(expand(&lab, "work", id), &math);
    let grant = json!([{"project":"demo","memory_id":id,"version":1}]);
    configure(&lab, json!([math]), grant, json!([]));
    let shared = suggest(&lab, "other", LEARN);
    let key = ticket(&shared);
    assert_eq!(shared["items"][0]["scope"], "global");
    assert_eq!(expand(&lab, "other", key)["items"][0]["body"], BODY);
    hidden(suggest(&lab, "unmapped", LEARN), &math);
    hidden(expand(&lab, "unmapped", key), &math);
    // A ticket from another workspace must not work even if demo owns this memory.
    hidden(expand(&lab, "work", key), &math);
    configure(&lab, json!([math]), json!([]), json!([]));
    hidden(expand(&lab, "other", key), &math);
    hidden(suggest(&lab, "other", LEARN), &math);
}

#[test]
fn revised_body_requires_a_new_card_and_a_new_ticket() {
    let (lab, mut math) = fixture();
    let before = suggest(&lab, "work", LEARN);
    let key = ticket(&before);
    lab.put("topics/a.md", "matrix 新版");
    lab.run(&["scan"]);
    hidden(expand(&lab, "work", key), &math);
    hidden(suggest(&lab, "work", LEARN), &math);
    math["version"] = json!(2);
    configure(&lab, json!([math]), json!([]), json!([]));
    hidden(expand(&lab, "work", key), &math);
    let after = suggest(&lab, "work", LEARN);
    assert_eq!(
        expand(&lab, "work", ticket(&after))["items"][0]["body"],
        "matrix 新版"
    );
    lab.config(json!([]));
    hidden(expand(&lab, "work", ticket(&after)), &math);
}

#[test]
fn same_revision_with_new_binding_position_invalidates_ticket() {
    use chm::{
        reconcile::open_vault,
        store::{Decision, DecisionBatch, Store},
    };
    let (lab, math) = fixture();
    let before = suggest(&lab, "work", LEARN);
    let key = ticket(&before);
    let id = math["memory_id"].as_str().unwrap();
    {
        let vault = open_vault(&lab.state).unwrap();
        let mut store = Store::open(&lab.state.join("memory.sqlite3"), &vault).unwrap();
        let observed = Decision::Observe {
            source_id: serde_json::from_value(before["items"][0]["source_id"].clone()).unwrap(),
            body: store.head(id).unwrap().unwrap().body,
        };
        store
            .commit(
                Some(1),
                DecisionBatch::new("new-observation", id, "demo", observed),
            )
            .unwrap();
    }
    hidden(expand(&lab, "work", key), &math);
    let after = suggest(&lab, "work", LEARN);
    assert_eq!(after["items"][0]["version"], 1);
    assert_ne!(key, ticket(&after));
}

#[test]
fn owner_inactivity_also_stops_expansion_after_disclosure() {
    let (lab, math) = fixture();
    configure(
        &lab,
        json!([math]),
        json!([{"project":"demo","memory_id":math["memory_id"],"version":1}]),
        json!([{"project":"demo","forget_after_days":3}]),
    );
    let before = suggest(&lab, "other", LEARN);
    age::revisions(&lab.state, 5);
    hidden(expand(&lab, "other", ticket(&before)), &math);
    for dir in ["work", "other"] {
        hidden(suggest(&lab, dir, LEARN), &math);
    }
}

#[test]
fn all_card_kinds_share_the_owner_window_and_pinning_cannot_restore_a_revoked_grant() {
    let lab = Lab::new();
    // Keep the same owner, topic and user attribution to isolate card kind.
    let notes = [
        ("knowledge", "矩阵乘法"),
        ("preference", "中文详解"),
        ("experience", "向量点积"),
        ("progress", "上次学到注意力权重"),
        ("background", "学过线性代数"),
    ];
    for (kind, hint) in notes {
        lab.put(&format!("topics/{kind}.md"), &format!("{kind} {hint}"));
    }
    lab.run(&["scan"]);
    let cards = notes.map(|(kind, hint)| {
        let mut item = card(&lab, "demo", kind, "attention", hint);
        item["kind"] = json!(kind);
        item
    });
    let grants = cards
        .each_ref()
        .map(|c| json!({"project":"demo","memory_id":c["memory_id"],"version":1}));
    let policy = json!([{"project":"demo","forget_after_days":7}]);
    configure(&lab, json!(cards), json!(grants), policy.clone());
    let curate = || lab.run(&["agent", "curate", "--project", "demo"])["curation"].clone();
    let edit = |change: &str| {
        lab.run(&[
            "agent",
            "policy",
            "--project",
            "demo",
            "--expected",
            curate()["policy_token"].as_str().unwrap(),
            "--edit",
            change,
        ]);
    };

    age::revisions(&lab.state, 6);
    let shared = suggest(&lab, "other", LEARN);
    let items = shared["items"].as_array().unwrap();
    assert_eq!(items.len(), cards.len());
    for c in &cards {
        assert!(items.iter().any(|i| i["scope"] == "global"
            && i["memory_id"] == c["memory_id"]
            && i["kind"] == c["kind"]));
    }
    age::revisions(&lab.state, 7);
    let sleeping = curate();
    let rows = sleeping["items"].as_array().unwrap();
    assert_eq!(rows.len(), cards.len());
    assert!(
        rows.iter()
            .all(|r| r["inactive_days"] == 7 && r["dormant"] == true)
    );
    for dir in ["work", "other"] {
        assert_eq!(suggest(&lab, dir, LEARN)["status"], "no-match");
    }
    for item in items {
        hidden(
            expand(&lab, "other", item["ticket"].as_str().unwrap()),
            item,
        );
    }

    // Relaxing the window restores the same approved versions without a scan.
    edit("8");
    assert_eq!(suggest(&lab, "other", LEARN), shared);
    for item in items {
        let body = expand(&lab, "other", item["ticket"].as_str().unwrap());
        assert_eq!(body["items"][0]["memory_id"], item["memory_id"]);
        assert_eq!(body["items"][0]["version"], 1);
        let kind = item["kind"].as_str().unwrap();
        let hint = item["hint"].as_str().unwrap();
        assert_eq!(body["items"][0]["body"], format!("{kind} {hint}"));
    }

    configure(&lab, json!(cards), json!([]), policy);
    assert_eq!(curate()["items"], sleeping["items"]);
    for item in items {
        let id = item["memory_id"].as_str().unwrap();
        edit(&format!("pin:{id}@1"));
        let local = suggest(&lab, "work", LEARN);
        assert!(
            local["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["memory_id"] == id)
        );
        hidden(suggest(&lab, "other", LEARN), item);
        hidden(
            expand(&lab, "other", item["ticket"].as_str().unwrap()),
            item,
        );
    }
    let pinned = curate();
    assert_eq!(pinned["pin_count"], cards.len());
    assert!(
        pinned["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| { r["pinned"] == true && r["dormant"] == false && r["tool_sessions"] == 0 })
    );
}

#[test]
fn dirty_capture_and_sealed_head_cannot_disclose_card_metadata() {
    let (lab, mut math) = fixture();
    let first = suggest(&lab, "work", LEARN);
    let key = ticket(&first);
    lab.put("topics/a.md", "api_key=synthetichidden");
    assert!(!lab.cli().arg("scan").output().unwrap().status.success());
    hidden(expand(&lab, "work", key), &math);
    hidden(suggest(&lab, "work", LEARN), &math);
    let mut child = lab
        .cli()
        .args(["scan", "--key-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&[17; 32]).unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    let diagnosis = lab.run(&["diagnose", "--project", "demo"]);
    let head = &diagnosis["items"][0];
    assert_eq!(head["memory_id"], math["memory_id"]);
    assert_eq!(head["version"], 2);
    assert!(
        head["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("restricted"))
    );
    math["version"] = json!(2);
    configure(&lab, json!([math]), json!([]), json!([]));
    let sealed = suggest(&lab, "work", LEARN);
    assert!(!sealed.to_string().contains("synthetichidden"));
    hidden(sealed, &math);
    hidden(expand(&lab, "work", key), &math);
}

#[test]
fn budgets_cover_the_entire_json_envelope_on_both_paths() {
    let (lab, math) = fixture();
    let reply = suggest(&lab, "work", LEARN);
    for args in [
        &["--layered-codex", "--query", LEARN][..],
        &["--expand-codex", ticket(&reply)],
    ] {
        let result = lab
            .cli()
            .current_dir(lab.dir.join("work"))
            .args(["recall", "--max-bytes", "192"])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success() && result.stdout.len() <= 192);
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["truncated"], true);
        hidden(report, &math);
    }
}

#[test]
fn policy_edits_preserve_approved_cards_and_corrections_revoke_old_tickets() {
    let (lab, mut math) = fixture();
    let report = lab.run(&["agent", "curate", "--project", "demo"]);
    let expected = report["curation"]["policy_token"].as_str().unwrap();
    lab.run(&[
        "agent",
        "policy",
        "--project",
        "demo",
        "--expected",
        expected,
        "--edit",
        "7",
    ]);
    let before = suggest(&lab, "work", LEARN);
    let key = ticket(&before);
    math["hint"] = json!("只看过入门示例");
    configure(
        &lab,
        json!([math]),
        json!([]),
        json!([{"project":"demo","forget_after_days":7}]),
    );
    hidden(expand(&lab, "work", key), &math);
    let after = suggest(&lab, "work", LEARN);
    assert_eq!(after["items"][0]["hint"], math["hint"]);
    assert_ne!(ticket(&after), key);
}

#[test]
fn ambiguous_modes_cannot_fall_back_to_full_body_search() {
    let (lab, _) = fixture();
    let reply = suggest(&lab, "work", LEARN);
    let key = ticket(&reply);
    for args in [
        &["--expand-codex", key, "--query", "matrix"][..],
        &["--layered-codex", "--expand-codex", key],
        &["--expand-codex", key, "--query-stdin"],
        &["--layered-codex"],
    ] {
        let result = lab
            .cli()
            .current_dir(lab.dir.join("work"))
            .arg("recall")
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success(), "{args:?}");
        assert!(result.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("matrix"));
    }
}

#[test]
fn explicit_style_overrides_user_preferences_without_hiding_knowledge() {
    let (lab, math) = fixture();
    lab.put("topics/style.md", "style 详细讲解");
    lab.run(&["scan"]);
    let mut style = card(&lab, "demo", "style", "attention", "详细讲解");
    style["kind"] = json!("preference");
    style["topics"] = json!(["attention", "events"]);
    configure(&lab, json!([style, math]), json!([]), json!([]));
    assert_eq!(
        suggest(&lab, "work", LEARN)["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let brief = suggest(&lab, "work", "简短解释 Self-Attention");
    assert_eq!(brief["items"].as_array().unwrap().len(), 1);
    assert_eq!(brief["items"][0]["memory_id"], math["memory_id"]);
    let events = suggest(&lab, "work", "教我事件驱动架构");
    assert_eq!(events["items"].as_array().unwrap().len(), 1);
    assert_eq!(events["items"][0]["memory_id"], style["memory_id"]);
    style["evidence"] = json!("inferred");
    configure(&lab, json!([style]), json!([]), json!([]));
    assert_eq!(suggest(&lab, "work", LEARN)["status"], "invalid-config");
}

#[test]
fn abstains_on_opt_out_or_unresolved_tasks_and_honors_explicit_changes_of_focus() {
    let (lab, math) = fixture();
    lab.put("topics/ui.md", "repair 先复现问题");
    lab.put("topics/events.md", "broker RabbitMQ 实践");
    lab.run(&["scan"]);
    let repair = card(&lab, "demo", "repair", "react", "先复现问题");
    let events = card(&lab, "demo", "broker", "events", "用过 RabbitMQ");
    configure(&lab, json!([repair, math, events]), json!([]), json!([]));
    for query in [
        "不要使用记忆，教我 Self-Attention",
        "教我事件驱动架构，不要调用 CHM",
        "Do not use memory. Fix React bug.",
        "不要修复 React Bug",
        "教我 Self-Attention，同时修复 React Bug",
        "教我自注意力和事件驱动架构",
        "React 发布日期是什么？",
    ] {
        let reply = suggest(&lab, "work", query);
        assert_eq!(reply["status"], "no-match", "{query}: {reply}");
        assert_eq!(reply["items"], json!([]), "{query}");
    }
    for (query, expected) in [
        ("不要修复 React Bug，教我 Self-Attention", &math),
        ("先教我自注意力，再修复 React Bug", &math),
        ("教我 Self-Attention，改为学习事件驱动架构", &events),
        ("修复 React Bug，这轮只学习事件驱动架构", &events),
        ("不要教我自注意力，只修复 React Bug", &repair),
    ] {
        let reply = suggest(&lab, "work", query);
        assert_eq!(
            reply["items"].as_array().unwrap().len(),
            1,
            "{query}: {reply}"
        );
        assert_eq!(
            reply["items"][0]["memory_id"], expected["memory_id"],
            "{query}"
        );
    }
}

#[test]
fn inaccessible_stale_and_overridden_cards_do_not_consume_the_only_slot() {
    let (lab, math) = fixture();
    lab.put("topics/style.md", "style 默认中文详解");
    lab.put("topics/old.md", "outdated 旧进度");
    lab.put("foreign/a.md", "matrix 其他项目");
    lab.run(&["scan"]);
    let mut style = card(&lab, "demo", "style", "attention", "默认中文详解");
    style["kind"] = json!("preference");
    let old = card(&lab, "demo", "outdated", "attention", "旧进度");
    let foreign = card(&lab, "other", "matrix", "attention", "其他项目");
    lab.put("topics/old.md", "outdated 新进度");
    lab.run(&["scan"]);
    let one = || {
        lab.run(&[
            "recall",
            "--cwd",
            lab.dir.join("work").to_str().unwrap(),
            "--layered-codex",
            "--query",
            "用英文简短解释 Self-Attention",
            "--max-items",
            "1",
        ])
    };
    let expected = one();
    assert_eq!(expected["items"][0]["memory_id"], math["memory_id"]);
    assert_eq!(expected["truncated"], false);
    configure(
        &lab,
        json!([foreign, old, style, math]),
        json!([]),
        json!([]),
    );
    assert_eq!(one(), expected);
}
