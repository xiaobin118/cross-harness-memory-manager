use chm::{
    Error, Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    store::{Decision, DecisionBatch, Store},
    vault::{BodyRef, Vault},
};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::fs;

const KEY_ID: &str = "0123456789abcdef0123456789abcdef";
const PRIVATE: &[u8] = b"# privateheading\napi_key=privatecontent\n";

struct Keys(Option<u8>);

impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        self.0
            .map(|v| DataKey::new([v; 32]))
            .ok_or(Error::KeyLocked)
    }
}

fn fixture() -> (tempfile::TempDir, Vault<Keys>, BodyRef) {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let source = dir.path().join("privateroot");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("privatepath.md"), PRIVATE).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "demo", &source).unwrap();
    let input = read(&discover(&root).unwrap()[0]).unwrap();
    let vault = Vault::new(&dir.path().join("vault"), KEY_ID, Keys(Some(7))).unwrap();
    let body = vault.put(input).unwrap();
    assert!(body.indexable().is_none());
    (dir, vault, body)
}

fn batch(body: &BodyRef) -> DecisionBatch {
    DecisionBatch::new(
        "event-1",
        "memory-1",
        "demo",
        Decision::Revise { body: body.clone() },
    )
    .with_stream("collector-1", 1)
}

fn ordinary(dir: &tempfile::TempDir, vault: &Vault<Keys>, content: &str) -> BodyRef {
    let source = dir.path().join("ordinary");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("topic.md"), content).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "demo", &source).unwrap();
    vault
        .put(read(&discover(&root).unwrap()[0]).unwrap())
        .unwrap()
}

fn assert_private(data: &[u8]) {
    let fingerprint = Sha256::digest(PRIVATE);
    let hex = format!("{fingerprint:x}");
    let json = serde_json::to_vec(&fingerprint[..]).unwrap();
    for marker in [
        b"privateroot".as_slice(),
        b"privatepath",
        b"privateheading",
        b"privatecontent",
        &fingerprint[..],
        hex.as_bytes(),
        &json,
    ] {
        assert!(!data.windows(marker.len()).any(|part| part == marker));
    }
}

#[test]
fn sensitive_event_keeps_plaintext_out_of_sqlite_and_fts() {
    let (dir, vault, body) = fixture();
    let db = dir.path().join("state.db");
    {
        let mut store = Store::open(&db, &vault).unwrap();
        store.commit(None, batch(&body)).unwrap();
        let reader = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let payload: Vec<u8> = reader
            .query_row(
                "SELECT CAST(payload AS BLOB) FROM events WHERE event_id = 'event-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_private(&payload);
        let text = std::str::from_utf8(&payload).unwrap();
        assert!(text.contains(body.blob_ref()) && text.contains("ciphertext_hash"));
        let indexed: i64 = reader
            .query_row("SELECT count(*) FROM memory_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(indexed, 0);
        assert!(store.search("demo", "privatecontent").unwrap().is_empty());
        // The last connection may checkpoint and unlink the WAL on close.
        assert_private(&fs::read(dir.path().join("state.db-wal")).unwrap());
    }
    assert_private(&fs::read(db).unwrap());
}

#[test]
fn missing_blob_rejects_new_event_without_advancing_cursor() {
    let (dir, vault, body) = fixture();
    fs::remove_file(dir.path().join("vault").join(body.blob_ref())).unwrap();
    let db = dir.path().join("state.db");
    let mut store = Store::open(&db, &vault).unwrap();
    assert!(matches!(
        store.commit(None, batch(&body)),
        Err(Error::SnapshotMissing)
    ));
    assert_eq!(store.cursor("collector-1").unwrap(), 0);
    assert!(store.head("memory-1").unwrap().is_none());
    let reader = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let count: i64 = reader
        .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn source_id_must_match_the_captured_evidence_before_becoming_event_metadata() {
    let (dir, vault, body) = fixture();
    let mut snapshot = vault.snapshot(&body).unwrap();
    let forged = serde_json::from_str::<chm::model::SourceId>("\"privatecontent\"").unwrap();
    snapshot.source_id = forged;
    assert_eq!(
        vault.put_sensitive(snapshot).unwrap_err().code(),
        "scope-mismatch"
    );
    let mut other = vault.snapshot(&body).unwrap();
    let dir_b = dir.path().join("project-b");
    fs::create_dir(&dir_b).unwrap();
    fs::write(dir_b.join("note.md"), "ordinary").unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "other", &dir_b).unwrap();
    let public = read(&discover(&root).unwrap()[0]).unwrap();
    other.source_id = public.source_id;
    other.evidence = public.evidence;
    assert_eq!(vault.put(other).unwrap_err().code(), "scope-mismatch");
    assert_eq!(fs::read_dir(dir.path().join("vault")).unwrap().count(), 1);
}

#[test]
fn locked_rebuild_restores_metadata_and_retry_needs_no_blob() {
    let (dir, vault, body) = fixture();
    let db = dir.path().join("state.db");
    let receipt = Store::open(&db, &vault)
        .unwrap()
        .commit(None, batch(&body))
        .unwrap();
    let blobs = dir.path().join("vault");
    let locked = Vault::new(&blobs, KEY_ID, Keys(None)).unwrap();
    let mut store = Store::open(&db, &locked).unwrap();
    store.rebuild().unwrap();
    let head = store.head("memory-1").unwrap().unwrap();
    assert_eq!(head.version, 1);
    assert_eq!(head.body, body);
    assert_eq!(store.cursor("collector-1").unwrap(), 1);
    assert!(store.search("demo", "privateheading").unwrap().is_empty());
    fs::remove_file(blobs.join(body.blob_ref())).unwrap();
    assert_eq!(store.commit(None, batch(&body)).unwrap(), receipt);
    assert_eq!(store.head("memory-1").unwrap().unwrap().version, 1);
}

#[test]
fn sensitive_replacement_removes_old_index_even_after_offline_rebuild() {
    let (dir, vault, body) = fixture();
    let db = dir.path().join("state.db");
    let mut store = Store::open(&db, &vault).unwrap();
    let old = ordinary(&dir, &vault, "priorword");
    store.commit(None, batch(&old)).unwrap();
    assert_eq!(store.search("demo", "priorword").unwrap(), ["memory-1"]);
    let replacement = DecisionBatch::new(
        "event-2",
        "memory-1",
        "demo",
        Decision::Revise { body: body.clone() },
    )
    .with_stream("collector-1", 2);
    store.commit(Some(1), replacement).unwrap();
    let reader = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let check = |store: &Store<'_, Keys>| {
        let head = store.head("memory-1").unwrap().unwrap();
        assert_eq!(head.version, 2);
        assert_eq!(head.body, body);
        assert!(store.search("demo", "priorword").unwrap().is_empty());
        assert!(store.search("demo", "privatecontent").unwrap().is_empty());
        let indexed: i64 = reader
            .query_row("SELECT count(*) FROM memory_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(indexed, 0);
        assert_private(&fs::read(dir.path().join("state.db-wal")).unwrap());
    };
    check(&store);
    fs::rename(dir.path().join("vault"), dir.path().join("offline")).unwrap();
    store.rebuild().unwrap();
    check(&store);
}

#[test]
fn missing_conflict_branch_leaves_cursor_and_conflicts_unchanged() {
    let (dir, vault, theirs) = fixture();
    let db = dir.path().join("state.db");
    let mut store = Store::open(&db, &vault).unwrap();
    let base = ordinary(&dir, &vault, "baseline");
    let ours = ordinary(&dir, &vault, "currentword");
    store.commit(None, batch(&base)).unwrap();
    let revision = DecisionBatch::new(
        "event-2",
        "memory-1",
        "demo",
        Decision::Revise { body: ours.clone() },
    )
    .with_stream("collector-1", 2);
    store.commit(Some(1), revision).unwrap();
    fs::remove_file(dir.path().join("vault").join(theirs.blob_ref())).unwrap();
    let conflict = DecisionBatch::new(
        "event-3",
        "memory-1",
        "demo",
        Decision::OpenConflict {
            conflict_id: "case-1".into(),
            base,
            ours,
            theirs,
        },
    )
    .with_stream("collector-1", 3);
    assert!(matches!(
        store.commit(Some(2), conflict),
        Err(Error::SnapshotMissing)
    ));
    assert_eq!(store.cursor("collector-1").unwrap(), 2);
    assert!(store.open_conflicts("memory-1").unwrap().is_empty());
    assert_eq!(store.search("demo", "currentword").unwrap(), ["memory-1"]);
    let reader = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let count: i64 = reader
        .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn sealed_conflict_branch_replays_without_unlocking_or_indexing_it() {
    let (dir, vault, theirs) = fixture();
    let db = dir.path().join("state.db");
    let mut store = Store::open(&db, &vault).unwrap();
    let base = ordinary(&dir, &vault, "baseline");
    let ours = ordinary(&dir, &vault, "liveword");
    store.commit(None, batch(&base)).unwrap();
    store
        .commit(
            Some(1),
            DecisionBatch::new(
                "e2",
                "memory-1",
                "demo",
                Decision::Revise { body: ours.clone() },
            ),
        )
        .unwrap();
    let conflict = DecisionBatch::new(
        "e3",
        "memory-1",
        "demo",
        Decision::OpenConflict {
            conflict_id: "case-1".into(),
            base,
            ours,
            theirs,
        },
    )
    .with_stream("collector-1", 2);
    let receipt = store.commit(Some(2), conflict).unwrap();
    assert_eq!((receipt.position, receipt.version), (3, 2));
    assert_private(&fs::read(dir.path().join("state.db-wal")).unwrap());
    drop(store);
    let locked = Vault::new(&dir.path().join("vault"), KEY_ID, Keys(None)).unwrap();
    let mut store = Store::open(&db, &locked).unwrap();
    store.rebuild().unwrap();
    assert_eq!(store.open_conflicts("memory-1").unwrap(), ["case-1"]);
    assert_eq!(store.search("demo", "liveword").unwrap(), ["memory-1"]);
    assert!(store.search("demo", "privatecontent").unwrap().is_empty());
    assert_private(&fs::read(dir.path().join("state.db-wal")).unwrap());
    drop(store);
    assert_private(&fs::read(db).unwrap());
}
