use super::*;
use chm::{
    collector::Collector,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    registry,
    store::{Decision, DecisionBatch, LoadStatus, Store},
    vault::Vault,
};

struct SyntheticKey;
impl KeyProvider for SyntheticKey {
    fn unlock(&self, _: &str) -> chm::Result<DataKey> {
        Ok(DataKey::new([49; 32]))
    }
}

struct Merge {
    f: Fixture,
    dsh: String,
    claude: String,
    parents: Vec<String>,
    output: String,
    binding: String,
    plan: Value,
    decision: Value,
}

impl Merge {
    fn new(into: bool) -> Self {
        let f = Fixture::new();
        let dsh = f.register("dsh");
        let claude = f.register("claude");
        f.replace("dsh/a.md", b"apricot-marker");
        f.replace("dsh/b.md", b"basil-marker");
        let scan = f.run(&["scan"]);
        let rows = scan["items"].as_array().unwrap();
        let parents: Vec<_> = rows
            .iter()
            .map(|r| r["memory_id"].as_str().unwrap().into())
            .collect();
        let a = rows[0]["source_id"].as_str().unwrap();
        let b = rows[1]["source_id"].as_str().unwrap();
        let preview = if into {
            f.run(&["merge", b, "--into", a])
        } else {
            f.run(&["merge", a, b])
        };
        let plan = preview["plan"].clone();
        let decision = f.run(&["apply", plan["plan_id"].as_str().unwrap()])["receipt"].clone();
        let output = plan["memory_id"].as_str().unwrap().to_string();
        let bind = f.run(&[
            "projection",
            "bind",
            &output,
            "--root",
            &claude,
            "--path",
            "shared.md",
        ]);
        let binding = bind["binding"]["binding_id"].as_str().unwrap().to_string();
        Self {
            f,
            dsh,
            claude,
            parents,
            output,
            binding,
            plan,
            decision,
        }
    }

    fn publish(&self) -> Value {
        let preview = self.f.run(&["projection", "plan", &self.binding]);
        let receipt = self
            .f
            .run(&["apply", preview["plan"]["plan_id"].as_str().unwrap()]);
        let before_scan = self.endpoint();
        assert_eq!(before_scan["file_published"], "confirmed");
        assert!(
            before_scan["feedback_blockers"]
                .as_array()
                .unwrap()
                .contains(&json!("capture-not-current"))
        );
        self.f.run(&["scan"]);
        self.f
            .expect_bytes("claude/shared.md", b"apricot-marker\n\nbasil-marker");
        receipt["receipt"].clone()
    }

    fn endpoint(&self) -> Value {
        let status = self.f.run(STATUS);
        for marker in [
            "apricot-marker",
            "basil-marker",
            "shared.md",
            "a.md",
            "blob_ref",
            "plaintext_hash",
            "ciphertext_hash",
        ] {
            assert!(!status.to_string().contains(marker));
        }
        status["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["source_id"] == self.binding)
            .unwrap()
            .clone()
    }

    fn report(&self) -> Value {
        let mut event = observation(&self.endpoint());
        event["kind"] = json!("tool-read");
        json!({"schema_version":1,"session_id":SESSION,"producer":"external","observations":[event]})
    }

    fn status(&self, store: &Store<'_, SyntheticKey>) -> LoadStatus {
        store
            .load_status("demo", None)
            .unwrap()
            .into_iter()
            .find(|i| i.source_id == self.binding)
            .unwrap()
    }
}

#[test]
fn another_publication_cannot_turn_a_manager_revision_into_a_direct_origin() {
    let m = Merge::new(false);
    m.publish();
    let state = m.f.dir().join("state");
    let path = m.f.dir().join("second");
    fs::create_dir(&path).unwrap();
    let second = registry::add(
        &state,
        RegisteredRoot::new(Harness::Claude, "demo", &path).unwrap(),
    )
    .unwrap();
    let signer = Agent::grant(&m.f, second.id(), 52);
    let vault = chm::reconcile::open_vault(&state).unwrap();
    let mut store = Store::open(&state.join("memory.sqlite3"), &vault).unwrap();
    let plan = store
        .plan_merge(&[m.output, m.parents[1].clone()], None)
        .unwrap();
    store.apply_merge(&plan.plan_id).unwrap();
    let binding = store.bind(&plan.memory_id, &second, "shared.md").unwrap();
    let projection = store.plan(&binding, 1, &second).unwrap();
    store.apply(&projection.plan_id, &second).unwrap();
    Collector::open(&state, &vault).unwrap().scan(None).unwrap();
    let output = store
        .load_status("demo", None)
        .unwrap()
        .into_iter()
        .find(|i| i.source_id == binding)
        .unwrap();
    assert_eq!(output.file_published, "confirmed");
    assert_eq!(output.feedback_blockers, ["input-blocked"]);
    assert!(
        output.lineage.as_ref().unwrap().inputs[0]
            .blockers
            .contains("unverified-source")
    );
    let report = json!({"schema_version":1,"session_id":SESSION,"producer":"external",
        "observations":[observation(&serde_json::to_value(output).unwrap())]});
    submit(&m.f, &signer.sign(1, &report), false);
    assert_eq!(store.agents("demo").unwrap()[0].last_seq, 0);
}

#[test]
fn dependency_policy_is_rechecked_for_new_frames_and_existing_observations() {
    let m = Merge::new(false);
    m.publish();
    let signer = Agent::grant(&m.f, &m.claude, 50);
    let report = m.report();
    let state = m.f.dir().join("state");
    let vault = Vault::new(
        &state.join("vault"),
        "12345678123456781234567812345678",
        SyntheticKey,
    )
    .unwrap();
    let store = Store::open(&state.join("memory.sqlite3"), &vault).unwrap();
    let mut collector = Collector::open(&state, &vault).unwrap();
    let send =
        |seq| store.submit_evidence("demo", signer.sign(seq, &report).to_string().as_bytes());
    assert!(matches!(send(1).unwrap(), chm::store::SignedOutcome::Receipt(r) if r.inserted == 1));
    let denied = |reason| {
        let item = m.status(&store);
        assert_eq!(item.file_published, "confirmed");
        assert!(!item.accepts_evidence);
        assert_eq!(item.authenticated_sessions, 0);
        assert!(item.feedback_blockers.contains(&"input-blocked"));
        assert!(
            item.lineage
                .unwrap()
                .inputs
                .iter()
                .any(|i| i.blockers.contains(reason))
        );
        assert!(send(2).is_err());
        assert_eq!(store.agents("demo").unwrap()[0].last_seq, 1);
        let history = store.evidence("demo", None).unwrap();
        assert_eq!(history.len(), 1);
        assert!(!history[0].current);
    };
    collector.mark_dirty(&m.dsh).unwrap();
    denied("capture-not-current");
    collector.scan(None).unwrap();
    assert_eq!(m.status(&store).recorded_sessions, 1);
    collector.mark_dirty(&m.claude).unwrap();
    assert_eq!(m.status(&store).feedback_blockers, ["capture-not-current"]);
    assert!(send(2).is_err());
    collector.scan(None).unwrap();
    m.f.replace("dsh/a.md", b"another revision");
    collector.capture(&m.dsh).unwrap();
    denied("pending-input");
    collector.drain().unwrap();
    denied("changed-revision");
    // An exact retry only acknowledges a committed frame. It cannot turn the
    // retained row back into evidence for a new parent revision.
    assert!(matches!(send(1).unwrap(), chm::store::SignedOutcome::Receipt(r) if r.inserted == 0));
    m.f.replace("dsh/a.md", b"apricot-marker");
    collector.scan(None).unwrap();
    denied("changed-revision");
    m.f.replace("dsh/b.md", b"synthetic password example");
    collector.scan(None).unwrap();
    denied("restricted");
}

#[test]
fn missing_approval_ambiguous_root_conflict_and_undo_cannot_be_bypassed() {
    let m = Merge::new(false);
    let receipt = m.publish();
    let signer = Agent::grant(&m.f, &m.claude, 51);
    let report = m.report();
    let state = m.f.dir().join("state");
    let vault = Vault::new(
        &state.join("vault"),
        "12345678123456781234567812345678",
        SyntheticKey,
    )
    .unwrap();
    let db = state.join("memory.sqlite3");
    let mut store = Store::open(&db, &vault).unwrap();
    let signed = signer.sign(1, &report).to_string();
    let denied = |store: &Store<'_, SyntheticKey>| {
        assert!(!m.status(store).accepts_evidence);
        assert!(store.submit_evidence("demo", signed.as_bytes()).is_err());
        assert!(store.evidence("demo", None).unwrap().is_empty());
    };
    assert!(m.status(&store).accepts_evidence);
    let mutable = rusqlite::Connection::open(&db).unwrap();
    mutable
        .execute("UPDATE merge_plans SET applied_position=NULL", [])
        .unwrap();
    denied(&store);
    store.rebuild().unwrap();
    assert!(m.status(&store).accepts_evidence);
    mutable
        .execute("UPDATE operations SET expected_ref='null'", [])
        .unwrap();
    denied(&store);
    store.rebuild().unwrap();
    assert!(m.status(&store).accepts_evidence);
    let first = &m.parents[0];
    let a = store.head(first).unwrap().unwrap().body;
    let conflict = Decision::OpenConflict {
        conflict_id: "synthetic".into(),
        base: a.clone(),
        ours: a.clone(),
        theirs: a,
    };
    store
        .commit(
            Some(1),
            DecisionBatch::new("synthetic", first, "demo", conflict),
        )
        .unwrap();
    denied(&store);
    assert!(
        m.status(&store).lineage.unwrap().inputs[0]
            .blockers
            .contains("open-conflict")
    );
    // Registration of the same path in another project invalidates the input
    // without changing either the approved output or its binding.
    registry::add(
        &state,
        RegisteredRoot::new(Harness::Dsh, "other", &m.f.dir().join("dsh")).unwrap(),
    )
    .unwrap();
    assert!(
        m.status(&store).lineage.unwrap().inputs[1]
            .blockers
            .contains("unverified-source")
    );
    assert!(store.load_status("other", None).unwrap().is_empty());
    assert!(store.submit_evidence("other", signed.as_bytes()).is_err());
    let undo =
        m.f.run(&["undo", receipt["operation_id"].as_str().unwrap()]);
    m.f.run(&["apply", undo["plan"]["plan_id"].as_str().unwrap()]);
    assert_eq!(m.status(&store).file_published, "unknown");
    assert!(
        m.status(&store)
            .feedback_blockers
            .contains(&"publication-required")
    );
    denied(&store);
}

#[test]
fn approved_publication_credits_only_the_signed_output_and_rechecks_grants() {
    for into in [false, true] {
        let m = Merge::new(into);
        let before = m.endpoint();
        assert_eq!(before["accepts_evidence"], false);
        assert!(
            before["feedback_blockers"]
                .as_array()
                .unwrap()
                .contains(&json!("publication-required"))
        );
        let published = m.publish();
        let no_grant = m.endpoint();
        assert_eq!(no_grant["file_published"], "confirmed");
        assert_eq!(no_grant["accepts_evidence"], false);
        assert_eq!(
            no_grant["feedback_blockers"],
            json!(["active-grant-required"])
        );
        let signer = Agent::grant(&m.f, &m.claude, 37);
        let source = Agent::grant(&m.f, &m.dsh, 38);
        let target = m.endpoint();
        assert_eq!(target["lineage"]["merge_plan_id"], m.plan["plan_id"]);
        assert_eq!(
            target["lineage"]["decision_position"],
            m.decision["position"]
        );
        assert_eq!(
            target["lineage"]["inputs"],
            json!([
                {"memory_id":m.parents[0],"version":1},
                {"memory_id":m.parents[1],"version":1}
            ])
        );
        assert_eq!(target["binding_position"], published["position"]);
        assert_eq!(
            format!("op-{}", target["publication_plan_id"].as_str().unwrap()),
            published["operation_id"]
        );
        assert_eq!(target["feedback_requires_signature"], true);
        assert_eq!(target["accepts_evidence"], true);
        assert_eq!(target["feedback_blockers"], json!([]));
        assert_eq!(target["export_blockers"], json!(["unverified-source"]));
        assert_eq!(
            m.f.run(&["context", "--project", "demo", "--ids", &m.output])["items"],
            json!([])
        );
        let report = m.report();
        let state = m.f.dir().join("state");
        let vault = chm::reconcile::open_vault(&state).unwrap();
        let mut store = chm::store::Store::open(&state.join("memory.sqlite3"), &vault).unwrap();
        let unsigned = chm::store::SessionReport::read(report.to_string().as_bytes()).unwrap();
        assert!(store.record_evidence("demo", unsigned).is_err());
        let transient = json!({"schema_version":1,"observations":report["observations"]});
        let temporary = chm::store::LoadEvidence::read(transient.to_string().as_bytes()).unwrap();
        assert!(store.load_status("demo", Some(temporary)).is_err());
        submit(&m.f, &source.sign(1, &report), false);
        assert_eq!(submit(&m.f, &signer.sign(1, &report), true)["inserted"], 1);
        store.rebuild().unwrap();
        let status = m.f.run(STATUS);
        for item in status["items"].as_array().unwrap() {
            let credited = item["source_id"] == m.binding;
            assert_eq!(
                item["tool_read"],
                if credited { "reported" } else { "unknown" }
            );
            assert_eq!(item["authenticated_sessions"], usize::from(credited));
            assert_eq!(item["session_loaded"], "unknown");
        }
        assert_eq!(m.f.run(LIST)["items"].as_array().unwrap().len(), 1);
        m.f.run(&[
            "agent",
            "revoke",
            "--project",
            "demo",
            "--agent",
            &signer.id,
        ]);
        assert_eq!(m.endpoint()["accepts_evidence"], false);
        assert_eq!(m.f.run(LIST)["items"][0]["current"], false);
        let new = Agent::grant(&m.f, &m.claude, 37);
        assert_ne!(new.id, signer.id);
        assert_eq!(m.endpoint()["authenticated_sessions"], 0);
        submit(&m.f, &signer.sign(2, &report), false);
        submit(&m.f, &new.sign(1, &report), true);
    }
}

#[test]
fn signed_merge_read_neither_boosts_parents_nor_authorizes_derived_recall() {
    use chm::store::{RecallRequest, recall_request};

    let m = Merge::new(false);
    m.publish();
    let signer = Agent::grant(&m.f, &m.claude, 53);
    let parents =
        || m.f.run(&["agent", "curate", "--project", "demo"])["curation"]["items"].clone();
    let before = parents();
    assert_eq!(before.as_array().unwrap().len(), m.parents.len());
    for id in &m.parents {
        let item = before
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["memory_id"] == *id)
            .unwrap();
        assert_eq!(item["tool_sessions"], 0);
        assert_eq!(item["last_tool_read_at"], Value::Null);
        assert!(item["importance"].is_number());
    }
    let frame = signer.sign(1, &m.report());
    assert_eq!(submit(&m.f, &frame, true)["inserted"], 1);
    assert_eq!(submit(&m.f, &frame, true)["inserted"], 0);
    assert_eq!(m.endpoint()["authenticated_sessions"], 1);
    assert_eq!(parents(), before);

    // Plant both the derived ID and a direct parent. Only the latter is
    // exportable, even when the former has a signed tool read and a grant.
    let cwd = dunce::canonicalize(m.f.dir()).unwrap();
    let granted = |id: &str| json!({"project":"demo","memory_id":id,"version":1});
    let card = |id: &str, hint: &str| {
        json!({"project":"demo","memory_id":id,"version":1,
        "kind":"knowledge","evidence":"user","topics":["attention"],"hint":hint})
    };
    let routes = json!({"schema_version":1,"projects":[{"cwd":cwd,"project":"consumer"}],
        "global":[granted(&m.output),granted(&m.parents[0])],
        "codex_cards":[card(&m.output,"merged-hint"),card(&m.parents[0],"direct-hint")]});
    m.f.replace("state/recall.json", routes.to_string().as_bytes());
    for query in [
        RecallRequest::LayeredCodex("教我自注意力"),
        RecallRequest::Full("marker"),
    ] {
        let bytes = recall_request(&cwd.join("state"), &cwd, query, 5, 16384).unwrap();
        let reply: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reply["items"].as_array().unwrap().len(), 1, "{reply}");
        assert_eq!(reply["items"][0]["memory_id"], m.parents[0]);
        assert_eq!(reply["items"][0]["scope"], "global");
        for marker in [&m.output[..], &m.binding, "merged-hint", "basil-marker"] {
            assert!(!reply.to_string().contains(marker));
        }
    }
}
