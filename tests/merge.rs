use chm::{
    Error, Result,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    reconcile::{ScanItem, scan},
    store::{Decision, DecisionBatch, Store},
    vault::Vault,
};
use std::{fs, slice};

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([73; 32]))
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    vault: Vault<Keys>,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let vault = Vault::new(
            &dir.path().join("vault"),
            "00000000000000000000000000000000",
            Keys,
        )
        .unwrap();
        Self { dir, vault }
    }
    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.dir.path().join("core.db"), &self.vault).unwrap()
    }
    fn write(&self, name: &str, project: &str, content: &str) -> ScanItem {
        let path = self.dir.path().join(name);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("topic.md"), content).unwrap();
        let root = RegisteredRoot::new(Harness::Dsh, project, &path).unwrap();
        scan(&mut self.store(), &[root]).unwrap().remove(0)
    }
    fn events(&self) -> u64 {
        rusqlite::Connection::open(self.dir.path().join("core.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap()
    }
}

#[test]
fn stale_merge_inputs_and_targets_never_partially_apply() {
    for edited in ["one", "two"] {
        let f = Fixture::new();
        let a = f.write("one", "p", "one");
        let b = f.write("two", "p", "two");
        let mut store = f.store();
        let plan = store
            .plan_merge(slice::from_ref(&a.memory_id), Some(&b.memory_id))
            .unwrap();
        f.write(edited, "p", "updated");
        let count = f.events();
        let old = store.head(&b.memory_id).unwrap();
        assert!(matches!(
            store.apply_merge(&plan.plan_id),
            Err(Error::StaleVersion)
        ));
        assert_eq!(store.head(&b.memory_id).unwrap(), old);
        assert_eq!(count, f.events());
    }
}

#[test]
fn merge_inputs_must_be_distinct_and_in_one_scope() {
    let f = Fixture::new();
    let a = f.write("one", "p", "one");
    let b = f.write("two", "q", "two");
    let mut store = f.store();
    let count = f.events();
    assert!(matches!(
        store.plan_merge(&[a.memory_id.clone(), b.memory_id.clone()], None),
        Err(Error::ScopeMismatch)
    ));
    assert!(matches!(
        store.plan_merge(&[b.memory_id], Some(&a.memory_id)),
        Err(Error::ScopeMismatch)
    ));
    assert!(
        store
            .plan_merge(&[a.memory_id.clone(), a.source_id.as_str().into()], None)
            .is_err()
    );
    assert!(
        store
            .plan_merge(slice::from_ref(&a.memory_id), Some(&a.memory_id))
            .is_err()
    );
    assert_eq!(f.events(), count);
}

#[test]
fn corrupted_scope_reference_cannot_leave_a_cross_project_preview() {
    let f = Fixture::new();
    let target = f.write("main", "p", "anchor");
    let source = f.write("source", "p", "addition");
    let foreign = f.write("other", "q", "foreign");
    let conn = rusqlite::Connection::open(f.dir.path().join("core.db")).unwrap();
    conn.execute(
        "UPDATE revisions SET body=(SELECT body FROM revisions WHERE memory_id=?1)
         WHERE memory_id=?2",
        [&foreign.memory_id, &source.memory_id],
    )
    .unwrap();
    let blobs = || fs::read_dir(f.dir.path().join("vault")).unwrap().count();
    let before = blobs();
    assert!(matches!(
        f.store()
            .plan_merge(&[source.memory_id], Some(&target.memory_id)),
        Err(Error::ScopeMismatch)
    ));
    assert_eq!(blobs(), before);
}

#[test]
fn conflict_opened_after_planning_blocks_apply_without_revision_change() {
    let f = Fixture::new();
    let a = f.write("one", "p", "one");
    let b = f.write("two", "p", "two");
    let mut store = f.store();
    let ids = [a.memory_id.clone(), b.memory_id.clone()];
    let plan = store.plan_merge(&ids, None).unwrap();
    let ours = store.head(&a.memory_id).unwrap().unwrap().body;
    let theirs = store.head(&b.memory_id).unwrap().unwrap().body;
    let batch = DecisionBatch::new(
        "open",
        &a.memory_id,
        "p",
        Decision::OpenConflict {
            conflict_id: "conflict".into(),
            base: ours.clone(),
            ours,
            theirs,
        },
    );
    store.commit(Some(1), batch).unwrap();
    let count = f.events();
    assert!(store.apply_merge(&plan.plan_id).is_err());
    assert!(store.plan_merge(&ids, None).is_err());
    assert!(store.head(&plan.memory_id).unwrap().is_none());
    assert_eq!(f.events(), count);
}

#[test]
fn sealed_merge_by_source_id_survives_replay_without_exposing_text() {
    let f = Fixture::new();
    let a = f.write("one", "p", "ordinary");
    let b = f.write("two", "p", "secret kumquat");
    let mut store = f.store();
    let plan = store
        .plan_merge(
            &[a.source_id.as_str().into(), b.source_id.as_str().into()],
            None,
        )
        .unwrap();
    let printed = format!("{plan:?} {}", serde_json::to_string(&plan).unwrap());
    for marker in [
        "ordinary",
        "kumquat",
        "blob_ref",
        "plaintext_hash",
        "ciphertext_hash",
    ] {
        assert!(!printed.contains(marker));
    }
    store.rebuild().unwrap();
    let receipt = store.apply_merge(&plan.plan_id).unwrap();
    let head = store.head(&plan.memory_id).unwrap().unwrap();
    assert!(head.body.indexable().is_none());
    assert_eq!(
        f.vault.get(&head.body).unwrap(),
        b"ordinary\n\nsecret kumquat"
    );
    assert!(store.search("p", "kumquat").unwrap().is_empty());
    let before = f.events();
    store.rebuild().unwrap();
    assert_eq!(f.store().apply_merge(&plan.plan_id).unwrap(), receipt);
    assert_eq!(f.events(), before);
    let conn = rusqlite::Connection::open(f.dir.path().join("core.db")).unwrap();
    let leaks: u64 = conn.query_row(
        "SELECT count(*) FROM events WHERE payload LIKE '%kumquat%' OR index_text LIKE '%kumquat%'",
        [], |r|r.get(0),
    ).unwrap();
    assert_eq!(leaks, 0);
}

#[test]
fn explicit_merge_confirmation_is_atomic_and_auditable() {
    let f = Fixture::new();
    let target = f.write("main", "p", "anchor");
    let source = f.write("source", "p", "addition");
    let mut store = f.store();
    let old = store.head(&target.memory_id).unwrap().unwrap();
    let plan = store
        .plan_merge(slice::from_ref(&source.memory_id), Some(&target.memory_id))
        .unwrap();
    assert_eq!(plan.diff.before_version, Some(1));
    assert_eq!(plan.diff.after_version, 2);
    assert!(plan.diff.redacted);
    let conn = rusqlite::Connection::open(f.dir.path().join("core.db")).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_write BEFORE INSERT ON revisions
        WHEN EXISTS (SELECT 1 FROM merge_plans WHERE applied_position IS NOT NULL)
        BEGIN SELECT RAISE(ABORT,'injected'); END;",
    )
    .unwrap();
    let count = f.events();
    assert!(store.apply_merge(&plan.plan_id).is_err());
    assert_eq!(f.events(), count);
    assert_eq!(store.head(&target.memory_id).unwrap().unwrap(), old);
    conn.execute_batch("DROP TRIGGER reject_write;").unwrap();
    let receipt = store.apply_merge(&plan.plan_id).unwrap();
    let new = store.head(&target.memory_id).unwrap().unwrap();
    let payload: String = conn
        .query_row(
            "SELECT e.payload FROM merge_plans m JOIN events e ON m.applied_position=e.position
         JOIN events p ON m.position=p.position AND p.event_id=e.causation_id
         WHERE e.position=?1 AND p.correlation_id=e.correlation_id",
            [receipt.position],
            |r| r.get(0),
        )
        .unwrap();
    let record: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(record[0]["policy"], plan.policy);
    assert_eq!(record[0]["actor"], "local-user");
    assert_eq!(record[0]["sources"][0]["memory_id"], source.memory_id);
    assert_eq!(
        record[0]["target"]["body"],
        serde_json::to_value(old.body).unwrap()
    );
    assert_eq!(record[0]["output"], serde_json::to_value(new.body).unwrap());
}

#[test]
fn simultaneous_apply_returns_one_receipt() {
    let f = Fixture::new();
    let a = f.write("one", "p", "one");
    let b = f.write("two", "p", "two");
    let plan = f
        .store()
        .plan_merge(&[a.memory_id, b.memory_id], None)
        .unwrap();
    let gate = std::sync::Barrier::new(2);
    let before = f.events();
    std::thread::scope(|scope| {
        let apply = || {
            let mut store = f.store();
            gate.wait();
            store.apply_merge(&plan.plan_id).unwrap()
        };
        let left = scope.spawn(apply);
        let right = scope.spawn(apply);
        assert_eq!(left.join().unwrap(), right.join().unwrap());
    });
    assert_eq!(f.events(), before + 1);
}
