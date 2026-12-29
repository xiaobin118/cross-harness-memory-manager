use chm::{
    Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    reconcile::{ScanItem, scan},
    review::Choice,
    store::{Decision, DecisionBatch, Store},
    vault::Vault,
};
use rusqlite::Connection;
use std::fs;

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([19; 32]))
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    vault: Vault<Keys>,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let vault = Vault::new(
            &temp.path().join("vault"),
            "0123456789abcdef0123456789abcdef",
            Keys,
        )
        .unwrap();
        Self { temp, vault }
    }
    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.temp.path().join("core.db"), &self.vault).unwrap()
    }
    fn db(&self) -> Connection {
        Connection::open(self.temp.path().join("core.db")).unwrap()
    }
    fn count(&self) -> u64 {
        self.db()
            .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap()
    }
    fn write(&self, root: &str, text: &str) -> RegisteredRoot {
        let path = self.temp.path().join(root);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("topic.md"), text).unwrap();
        RegisteredRoot::new(Harness::Dsh, "demo", &path).unwrap()
    }
    fn observe(&self, root: &str, text: &str) -> ScanItem {
        scan(&mut self.store(), &[self.write(root, text)])
            .unwrap()
            .remove(0)
    }
    fn central(&self, id: &str, version: u64, text: &str) {
        let root = self.write("other", text);
        let body = self
            .vault
            .put(read(&discover(&root).unwrap()[0]).unwrap())
            .unwrap();
        let batch = DecisionBatch::new(
            &format!("edit-{version}"),
            id,
            "demo",
            Decision::Revise { body },
        );
        self.store().commit(Some(version), batch).unwrap();
    }
    fn conflict(&self, local: &str) -> ScanItem {
        let initial = self.observe("local", "base");
        self.central(&initial.memory_id, 1, "central");
        let item = self.observe("local", local);
        assert_eq!(item.action, "conflict");
        item
    }
    fn body(&self, id: &str) -> String {
        let head = self.store().head(id).unwrap().unwrap();
        String::from_utf8(self.vault.get(&head.body).unwrap()).unwrap()
    }
}

#[test]
fn invalid_branch_scope_is_rejected_before_persisting_review_text() {
    let f = Fixture::new();
    f.conflict("branch");
    let root = f.write("different", "elsewhere");
    let other = RegisteredRoot::new(Harness::Dsh, "different", root.path()).unwrap();
    let foreign = f
        .vault
        .put(read(&discover(&other).unwrap()[0]).unwrap())
        .unwrap();
    f.db()
        .execute(
            "UPDATE conflicts SET base=?1",
            [serde_json::to_string(&foreign).unwrap()],
        )
        .unwrap();
    let mut store = f.store();
    let view = store.conflicts().unwrap().remove(0);
    let count = || fs::read_dir(f.temp.path().join("vault")).unwrap().count();
    let before = count();
    let result = store.resolve(
        &view.conflict_id,
        &view.token,
        Choice::Text("editorial".into()),
    );
    assert!(matches!(result, Err(chm::Error::ScopeMismatch)));
    assert_eq!(count(), before);
}

#[test]
fn rejected_edits_remain_rejected_through_observation_gaps() {
    for missing in [true, false] {
        let f = Fixture::new();
        let item = f.conflict("branch");
        let view = f.store().conflicts().unwrap().remove(0);
        f.store()
            .resolve(&view.conflict_id, &view.token, Choice::Central)
            .unwrap();
        let root = f.write("local", "branch");
        let path = root.path().join("topic.md");
        if missing {
            fs::remove_file(path).unwrap();
        } else {
            fs::write(path, [0xff]).unwrap();
        }
        scan(&mut f.store(), &[root]).unwrap();
        f.store().rebuild().unwrap();
        f.central(&item.memory_id, 2, "next central");
        assert_ne!(f.observe("local", "branch").action, "conflict");
        assert!(f.store().conflicts().unwrap().is_empty());
        assert_eq!(f.observe("local", "branch").action, "unchanged");
        assert_eq!(f.observe("local", "fresh branch").action, "conflict");
    }
}

#[test]
fn rejected_line_endings_are_semantic_but_confirmed_writes_reset_the_watermark() {
    let f = Fixture::new();
    let item = f.conflict("branch\n");
    let view = f.store().conflicts().unwrap().remove(0);
    f.store()
        .resolve(&view.conflict_id, &view.token, Choice::Central)
        .unwrap();
    assert_eq!(f.observe("local", "branch\r\n").action, "rejected");
    assert_eq!(f.observe("local", "branch\r\n").action, "unchanged");
    let target = f.write("local", "central");
    let body = f
        .vault
        .put(read(&discover(&target).unwrap()[0]).unwrap())
        .unwrap();
    let ack = Decision::ConfirmProjection {
        source_id: item.source_id,
        body,
    };
    f.store()
        .commit(
            Some(2),
            DecisionBatch::new("write", &item.memory_id, "demo", ack),
        )
        .unwrap();
    f.store().rebuild().unwrap();
    assert_eq!(f.observe("local", "branch\r\n").action, "adopted");
}

#[test]
fn resolve_requires_current_inputs() {
    for change_head in [true, false] {
        let f = Fixture::new();
        let item = f.conflict("branch");
        let open = f.store().conflicts().unwrap().remove(0);
        let review = f.store().conflict(&open.conflict_id).unwrap();
        assert_eq!(review.memory_id, item.memory_id);
        assert_eq!(review.token, open.token);
        if change_head {
            f.central(&item.memory_id, 2, "newer");
        } else {
            assert_eq!(f.observe("local", "replaced").action, "conflict");
        }
        let count = f.count();
        let before = f.body(&item.memory_id);
        assert!(
            f.store()
                .resolve(&open.conflict_id, &review.token, Choice::Source(None))
                .is_err()
        );
        assert_eq!(f.count(), count);
        assert_eq!(f.body(&item.memory_id), before);
        assert_eq!(f.store().open_conflicts(&item.memory_id).unwrap().len(), 1);
    }
}

#[test]
fn merge_creates_new_memory() {
    let f = Fixture::new();
    let sources = [
        f.observe("one", "alpha").memory_id,
        f.observe("two", "bravo").memory_id,
    ];
    let plan = f.store().plan_merge(&sources, None).unwrap();
    assert!(!sources.contains(&plan.memory_id));
    assert!(f.store().head(&plan.memory_id).unwrap().is_none());
    let result = f.store().apply_merge(&plan.plan_id).unwrap();
    assert_eq!(result.version, 1);
    f.store().rebuild().unwrap();
    let count = f.count();
    assert_eq!(f.store().apply_merge(&plan.plan_id).unwrap(), result);
    assert_eq!(f.count(), count);
    let combined = f.body(&plan.memory_id);
    assert!(combined.find("alpha").unwrap() < combined.find("bravo").unwrap());
    assert_eq!(f.body(&sources[0]), "alpha");
    assert_eq!(f.body(&sources[1]), "bravo");
    assert_eq!(f.store().memories(None).unwrap().len(), 3);
}

#[test]
fn merge_into_preserves_other_sources() {
    let f = Fixture::new();
    let sources = [
        f.observe("one", "alpha").memory_id,
        f.observe("two", "bravo").memory_id,
    ];
    let target = f.observe("target", "origin").memory_id;
    let plan = f.store().plan_merge(&sources, Some(&target)).unwrap();
    assert_eq!(plan.memory_id, target);
    assert_eq!(f.body(&target), "origin");
    assert_eq!(f.store().apply_merge(&plan.plan_id).unwrap().version, 2);
    let combined = f.body(&target);
    assert!(
        combined.starts_with("origin") && combined.contains("alpha") && combined.contains("bravo")
    );
    for (id, text) in sources.iter().zip(["alpha", "bravo"]) {
        assert_eq!(f.body(id), text);
        assert_eq!(f.store().summary(id).unwrap().version, 1);
    }
    assert_eq!(f.store().memories(None).unwrap().len(), 3);
}

#[test]
fn retrying_a_decision_after_rebuild_does_not_edit_or_reopen() {
    for take_source in [true, false] {
        let f = Fixture::new();
        let item = f.conflict("branch");
        let view = f.store().conflicts().unwrap().remove(0);
        assert!(
            view.source_ids
                .iter()
                .any(|id| id == item.source_id.as_str())
        );
        let choose = || {
            if take_source {
                Choice::Source(Some(item.source_id.as_str().to_owned()))
            } else {
                Choice::Central
            }
        };
        let resolve = |choice| f.store().resolve(&view.conflict_id, &view.token, choice);
        let first = resolve(choose()).unwrap();
        assert_eq!(first.version, if take_source { 3 } else { 2 });
        assert_eq!(
            f.body(&item.memory_id),
            if take_source { "branch" } else { "central" }
        );
        assert!(f.store().conflicts().unwrap().is_empty());
        let count = f.count();
        f.store().rebuild().unwrap();
        assert_eq!(resolve(choose()).unwrap(), first);
        assert!(resolve(Choice::Text("different".into())).is_err());
        assert_eq!(f.observe("local", "branch").action, "unchanged");
        assert_eq!(f.count(), count);
        assert!(f.store().conflicts().unwrap().is_empty());
        if !take_source {
            f.central(&item.memory_id, 2, "new head");
            let count = f.count();
            assert_eq!(f.observe("local", "branch").action, "unchanged");
            assert_eq!(f.count(), count);
            assert!(f.store().conflicts().unwrap().is_empty());
        }
    }
}

#[test]
fn cannot_choose_an_unrelated_source() {
    let f = Fixture::new();
    let item = f.conflict("branch");
    let unrelated = f.observe("another", "branch");
    let view = f.store().conflicts().unwrap().remove(0);
    let count = f.count();
    let choice = Choice::Source(Some(unrelated.source_id.as_str().to_owned()));
    assert!(
        f.store()
            .resolve(&view.conflict_id, &view.token, choice)
            .is_err()
    );
    assert_eq!(f.count(), count);
    assert_eq!(f.body(&item.memory_id), "central");
}

#[test]
fn opposing_reviewers_cannot_both_commit_the_same_token() {
    let f = Fixture::new();
    let item = f.conflict("branch");
    let view = f.store().conflicts().unwrap().remove(0);
    let count = f.count();
    let ready = std::sync::Barrier::new(2);
    let resolve = |choice| {
        let mut store = f.store();
        ready.wait();
        store.resolve(&view.conflict_id, &view.token, choice)
    };
    let (central, source) = std::thread::scope(|scope| {
        let central = scope.spawn(|| resolve(Choice::Central));
        let source = resolve(Choice::Source(None));
        (central.join().unwrap(), source)
    });
    assert_ne!(central.is_ok(), source.is_ok());
    assert_eq!(f.count(), count + 1);
    f.store().rebuild().unwrap();
    assert!(f.store().conflicts().unwrap().is_empty());
    assert_eq!(
        f.body(&item.memory_id),
        if central.is_ok() { "central" } else { "branch" }
    );
}

#[test]
fn failure_during_close_rolls_back_the_whole_decision() {
    let f = Fixture::new();
    let item = f.conflict("branch");
    let view = f.store().conflicts().unwrap().remove(0);
    let before = f.count();
    let db = f.db();
    db.execute_batch(
        "CREATE TRIGGER block_close AFTER UPDATE OF status ON conflicts
                      BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
    )
    .unwrap();
    let resolve = || {
        f.store()
            .resolve(&view.conflict_id, &view.token, Choice::Source(None))
    };
    assert!(resolve().is_err());
    assert_eq!(f.count(), before);
    assert_eq!(f.body(&item.memory_id), "central");
    assert!(f.store().search("demo", "branch").unwrap().is_empty());
    assert_eq!(
        f.store().conflict(&view.conflict_id).unwrap().token,
        view.token
    );
    db.execute_batch("DROP TRIGGER block_close").unwrap();
    assert_eq!(resolve().unwrap().version, 3);
    assert_eq!(f.body(&item.memory_id), "branch");
    assert_eq!(
        f.store().search("demo", "branch").unwrap(),
        [item.memory_id]
    );
}

#[test]
fn custom_text_inherits_sealed_branch_without_leaking_to_history_or_search() {
    let f = Fixture::new();
    let item = f.conflict("api_key=sealedbranchmarker");
    let mut store = f.store();
    let view = store.conflicts().unwrap().remove(0);
    let public = serde_json::to_string(&view).unwrap();
    assert!(!public.contains("sealedbranchmarker"));
    let custom = || Choice::Text("custommergedmarker".into());
    let receipt = store
        .resolve(&view.conflict_id, &view.token, custom())
        .unwrap();
    assert_eq!(receipt.version, 3);
    assert_eq!(f.body(&item.memory_id), "custommergedmarker");
    let count = f.count();
    store.rebuild().unwrap();
    assert_eq!(
        store
            .resolve(&view.conflict_id, &view.token, custom())
            .unwrap(),
        receipt
    );
    assert!(
        store
            .resolve(
                &view.conflict_id,
                &view.token,
                Choice::Text("different".into())
            )
            .is_err()
    );
    assert_eq!(f.count(), count);
    assert!(!store.summary(&item.memory_id).unwrap().indexed);
    for filename in ["core.db", "core.db-wal"] {
        let bytes = fs::read(f.temp.path().join(filename)).unwrap();
        for marker in ["sealedbranchmarker", "custommergedmarker"] {
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|part| part == marker.as_bytes())
            );
            assert!(store.search("demo", marker).unwrap().is_empty());
        }
    }
}
