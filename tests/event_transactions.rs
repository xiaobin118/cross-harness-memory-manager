use chm::{
    Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    store::{Decision, DecisionBatch, Store},
    vault::{BodyRef, Vault},
};
use rusqlite::Connection;
use std::fs;

struct Keys;

impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([7; 32]))
    }
}

fn fixture() -> (tempfile::TempDir, Vault<Keys>) {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let vault = Vault::new(
        &dir.path().join("vault"),
        "0123456789abcdef0123456789abcdef",
        Keys,
    )
    .unwrap();
    (dir, vault)
}

fn snapshot(vault: &Vault<Keys>, project: &str, text: &str) -> BodyRef {
    let source = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    fs::write(source.path().join("note.md"), text).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, project, source.path()).unwrap();
    vault
        .put(read(&discover(&root).unwrap()[0]).unwrap())
        .unwrap()
}

fn batch(event: &str, seq: u64, body: BodyRef) -> DecisionBatch {
    DecisionBatch::new(event, "memory-1", "demo", Decision::Revise { body })
        .with_stream("collector-1", seq)
}

#[test]
fn cursor_abort_rolls_back_event_revision_and_fts_then_retry_succeeds() {
    let (dir, vault) = fixture();
    let path = dir.path().join("state.db");
    let mut store = Store::open(&path, &vault).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_cursor BEFORE INSERT ON consumer_cursors
         WHEN EXISTS (SELECT 1 FROM events)
          AND EXISTS (SELECT 1 FROM revisions)
          AND EXISTS (SELECT 1 FROM memory_fts)
         BEGIN SELECT RAISE(ABORT, 'injected cursor failure'); END;",
    )
    .unwrap();
    let body = snapshot(&vault, "demo", "orchard");
    let first = batch("event-1", 1, body.clone());
    assert!(store.commit(None, first.clone()).is_err());
    assert!(store.head("memory-1").unwrap().is_none());
    assert!(store.search("demo", "orchard").unwrap().is_empty());
    assert_eq!(store.cursor("collector-1").unwrap(), 0);
    for table in ["events", "revisions", "memory_fts", "consumer_cursors"] {
        let count: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    db.execute_batch("DROP TRIGGER fail_cursor").unwrap();
    let receipt = store.commit(None, first.clone()).unwrap();
    assert_eq!((receipt.position, receipt.version), (1, 1));
    assert_eq!(store.commit(None, first).unwrap(), receipt);
    assert_eq!(store.head("memory-1").unwrap().unwrap().body, body);
    assert_eq!(store.search("demo", "orchard").unwrap(), ["memory-1"]);
    assert_eq!(store.cursor("collector-1").unwrap(), 1);
}

#[test]
fn sequence_gap_preserves_head_and_replay_until_missing_event_arrives() {
    let (dir, vault) = fixture();
    let mut store = Store::open(&dir.path().join("state.db"), &vault).unwrap();
    let first = batch("event-1", 1, snapshot(&vault, "demo", "orchard"));
    let receipt = store.commit(None, first.clone()).unwrap();
    let third = batch("event-3", 3, snapshot(&vault, "demo", "forest"));
    assert_eq!(
        store.commit(Some(1), third.clone()).unwrap_err().code(),
        "sequence-gap"
    );
    assert_eq!(store.head("memory-1").unwrap().unwrap().version, 1);
    assert_eq!(store.cursor("collector-1").unwrap(), 1);
    assert!(store.search("demo", "forest").unwrap().is_empty());
    assert_eq!(store.commit(None, first).unwrap(), receipt);
    let second = batch("event-2", 2, snapshot(&vault, "demo", "grove"));
    store.commit(Some(1), second).unwrap();
    let last = store.commit(Some(2), third).unwrap();
    assert_eq!((last.position, last.version), (3, 3));
    assert_eq!(store.cursor("collector-1").unwrap(), 3);
}

#[test]
fn search_isolates_projects_with_matching_terms() {
    let (dir, vault) = fixture();
    let mut store = Store::open(&dir.path().join("state.db"), &vault).unwrap();
    let first = batch("event-1", 1, snapshot(&vault, "demo", "orchard"));
    store.commit(None, first).unwrap();
    let body = snapshot(&vault, "other", "orchard");
    let other = DecisionBatch::new("event-2", "memory-2", "other", Decision::Revise { body })
        .with_stream("collector-2", 1);
    store.commit(None, other).unwrap();
    assert_eq!(store.search("demo", "orchard").unwrap(), ["memory-1"]);
    assert_eq!(store.search("other", "orchard").unwrap(), ["memory-2"]);
    assert!(store.search("unknown", "orchard").unwrap().is_empty());
}
