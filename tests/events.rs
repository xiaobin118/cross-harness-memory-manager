use chm::{
    Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    store::{Decision, DecisionBatch, Store},
    vault::{BodyRef, Vault},
};
use std::{fs, sync::Barrier};

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([7; 32]))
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
            &temp.path().join("blobs"),
            "0123456789abcdef0123456789abcdef",
            Keys,
        )
        .unwrap();
        Self { temp, vault }
    }

    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.temp.path().join("core.db"), &self.vault).unwrap()
    }

    fn body(&self, text: &str) -> BodyRef {
        let dir = self.temp.path().join("source");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("topic.md"), text).unwrap();
        let root = RegisteredRoot::new(Harness::Dsh, "demo", &dir).unwrap();
        self.vault
            .put(read(&discover(&root).unwrap()[0]).unwrap())
            .unwrap()
    }
}

fn edit(id: &str, body: BodyRef) -> DecisionBatch {
    DecisionBatch::new(id, "mem", "demo", Decision::Revise { body })
}

#[test]
fn duplicate_delivery_is_idempotent() {
    let f = Fixture::new();
    let first = edit("e1", f.body("alpha")).with_stream("dsh", 1);
    let mut store = f.store();
    let receipt = store.commit(None, first.clone()).unwrap();
    let second = edit("e2", f.body("bravo")).with_stream("dsh", 2);
    store.commit(Some(1), second).unwrap();
    drop(store);

    let mut reopened = f.store();
    assert_eq!(reopened.commit(None, first).unwrap(), receipt);
    assert_eq!(receipt.version, 1);
    assert_eq!(reopened.cursor("dsh").unwrap(), 2);
    let mismatch = edit("e1", f.body("charlie")).with_stream("dsh", 1);
    assert_eq!(
        reopened.commit(None, mismatch).unwrap_err().code(),
        "event-id-conflict"
    );
    assert_eq!(reopened.head("mem").unwrap().unwrap().version, 2);
}

#[test]
fn stale_expected_version_fails() {
    let f = Fixture::new();
    f.store()
        .commit(None, edit("initial", f.body("alpha")))
        .unwrap();
    let writes = [edit("left", f.body("left")), edit("right", f.body("right"))];
    let barrier = Barrier::new(2);
    std::thread::scope(|scope| {
        let writers = writes.map(|batch| {
            let mut store = f.store();
            let start = &barrier;
            scope.spawn(move || {
                start.wait();
                store.commit(Some(1), batch)
            })
        });
        let results = writers.map(|w| w.join().unwrap());
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            results.into_iter().find_map(Result::err).unwrap().code(),
            "stale-version"
        );
    });
    assert_eq!(f.store().head("mem").unwrap().unwrap().version, 2);
}

#[test]
fn mismatched_project_cannot_relabel_a_snapshot() {
    let f = Fixture::new();
    let mut store = f.store();
    let forged = DecisionBatch::new(
        "e1",
        "mem",
        "other",
        Decision::Revise {
            body: f.body("alpha"),
        },
    );
    assert_eq!(
        store.commit(None, forged).unwrap_err().code(),
        "scope-mismatch"
    );
    assert!(store.head("mem").unwrap().is_none());
    assert!(store.search("other", "alpha").unwrap().is_empty());
}

#[test]
fn unsupported_or_incomplete_schema_is_not_accepted() {
    let f = Fixture::new();
    let path = f.temp.path().join("core.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA user_version=999;").unwrap();
    assert!(matches!(
        Store::open(&path, &f.vault),
        Err(chm::Error::DatabaseIncompatible)
    ));
    db.execute_batch("PRAGMA user_version=1; CREATE TABLE memory_fts(body TEXT);")
        .unwrap();
    assert!(matches!(
        Store::open(&path, &f.vault),
        Err(chm::Error::DatabaseIncompatible)
    ));
}

#[test]
fn external_replace_cannot_overwrite_an_existing_event() {
    let f = Fixture::new();
    let mut store = f.store();
    let batch = edit("original", f.body("alpha")).with_stream("collector", 1);
    let receipt = store.commit(None, batch.clone()).unwrap();
    let db = rusqlite::Connection::open(f.temp.path().join("core.db")).unwrap();
    db.execute_batch("PRAGMA recursive_triggers=OFF").unwrap();
    for (entry, position, seq) in [("original", 2, 2), ("other", 1, 2), ("other", 2, 1)] {
        assert!(db.execute("INSERT OR REPLACE INTO events
            (event_id,position,memory_id,scope,version,correlation_id,collector_id,source_seq,payload)
            VALUES (?1,?2,'mem','scope',1,'trace','collector',?3,'[{}]')",
            rusqlite::params![entry,position,seq]).is_err());
    }
    store.rebuild().unwrap();
    assert_eq!(store.commit(None, batch).unwrap(), receipt);
}

#[test]
fn same_delivery_racing_on_two_connections_returns_one_receipt() {
    let f = Fixture::new();
    let batch = edit("retry", f.body("alpha")).with_stream("dsh", 1);
    let barrier = Barrier::new(2);
    let connections = [f.store(), f.store()];
    std::thread::scope(|scope| {
        let writers = connections.map(|mut store| {
            let batch = batch.clone();
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                store.commit(None, batch).unwrap()
            })
        });
        let [first, second] = writers.map(|writer| writer.join().unwrap());
        assert_eq!(first, second);
        assert_eq!((first.position, first.version), (1, 1));
    });
    let mut store = f.store();
    let next = store
        .commit(Some(1), edit("next", f.body("bravo")).with_stream("dsh", 2))
        .unwrap();
    assert_eq!((next.position, next.version), (2, 2));
}

#[test]
fn observation_and_projection_confirmation_only_advance_position() {
    let f = Fixture::new();
    let mut store = f.store();
    let a = f.body("alpha");
    let source_id = f.vault.snapshot(&a).unwrap().source_id;
    store.commit(None, edit("e1", a.clone())).unwrap();
    let observation = DecisionBatch::new(
        "e2",
        "mem",
        "demo",
        Decision::Observe {
            source_id: source_id.clone(),
            body: a.clone(),
        },
    );
    let ack = DecisionBatch::new(
        "e3",
        "mem",
        "demo",
        Decision::ConfirmProjection { source_id, body: a },
    );
    for (batch, pos) in [(observation, 2), (ack, 3)] {
        let receipt = store.commit(Some(1), batch).unwrap();
        assert_eq!((receipt.position, receipt.version), (pos, 1));
    }
    store.rebuild().unwrap();
    assert_eq!(store.head("mem").unwrap().unwrap().version, 1);
}

#[test]
fn rebuild_matches_live_state() {
    let f = Fixture::new();
    let mut store = f.store();
    let a = f.body("alpha");
    let b = f.body("bravo");
    let c = f.body("charlie");
    let source_id = f.vault.snapshot(&a).unwrap().source_id;
    let initial = edit("e1", a.clone())
        .and(Decision::Observe {
            source_id,
            body: a.clone(),
        })
        .with_stream("collector", 1);
    store.commit(None, initial).unwrap();
    store
        .commit(Some(1), edit("e2", b.clone()).with_stream("collector", 2))
        .unwrap();
    let conflict = DecisionBatch::new(
        "e3",
        "mem",
        "demo",
        Decision::OpenConflict {
            conflict_id: "case-1".into(),
            base: a,
            ours: b.clone(),
            theirs: c,
        },
    )
    .with_stream("collector", 3)
    .with_trace("trace", "e2");
    let receipt = store.commit(Some(2), conflict).unwrap();
    assert_eq!((receipt.position, receipt.version), (3, 2));

    let check = |s: &Store<'_, Keys>| {
        let head = s.head("mem").unwrap().unwrap();
        assert_eq!(head.version, 2);
        assert_eq!(head.body, b);
        assert_eq!(s.open_conflicts("mem").unwrap(), ["case-1"]);
        assert_eq!(s.cursor("collector").unwrap(), 3);
        assert!(s.search("demo", "alpha").unwrap().is_empty());
        assert!(s.search("demo", "charlie").unwrap().is_empty());
        assert_eq!(s.search("demo", "bravo").unwrap(), ["mem"]);
    };
    check(&store);
    let db = rusqlite::Connection::open(f.temp.path().join("core.db")).unwrap();
    let trace: (String, String, i64) = db
        .query_row(
            "SELECT correlation_id, causation_id, source_seq FROM events WHERE event_id='e3'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(trace, ("trace".into(), "e2".into(), 3));
    db.execute_batch("DELETE FROM conflicts; DELETE FROM revisions; DELETE FROM memory_fts; DELETE FROM consumer_cursors;").unwrap();
    assert!(store.head("mem").unwrap().is_none());
    fs::rename(f.temp.path().join("blobs"), f.temp.path().join("offline")).unwrap();
    for _ in 0..2 {
        store.rebuild().unwrap();
        check(&store);
    }
}
