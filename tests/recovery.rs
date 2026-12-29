use chm::{
    Error, Result,
    collector::Collector,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    registry,
    store::Store,
    vault::Vault,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

const KEY_ID: &str = "0123456789abcdef0123456789abcdef";

struct Keys(bool);
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        if self.0 {
            Ok(DataKey::new([11; 32]))
        } else {
            Err(Error::KeyLocked)
        }
    }
}

struct Fixture {
    _temp: tempfile::TempDir,
    state: PathBuf,
    root: RegisteredRoot,
    vault: Vault<Keys>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let dir = temp.path().join("source");
        fs::create_dir(&dir).unwrap();
        let state = temp.path().join("state");
        let root = registry::add(
            &state,
            RegisteredRoot::new(Harness::Dsh, "demo", &dir).unwrap(),
        )
        .unwrap();
        let vault = Vault::new(&state.join("vault"), KEY_ID, Keys(true)).unwrap();
        Self {
            _temp: temp,
            state,
            root,
            vault,
        }
    }

    fn write(&self, text: &str) {
        fs::write(self.root.path().join("privatepath.md"), text).unwrap();
    }

    fn central(&self) -> Connection {
        Connection::open(self.state.join("memory.sqlite3")).unwrap()
    }

    fn history(&self) -> Vec<String> {
        let db = self.central();
        let mut stmt = db
            .prepare("SELECT body FROM revisions ORDER BY version")
            .unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|row| {
                let body = serde_json::from_str(&row.unwrap()).unwrap();
                String::from_utf8(self.vault.get(&body).unwrap()).unwrap()
            })
            .collect()
    }

    fn collector(&self) -> Collector<'_, Keys> {
        Collector::open(&self.state, &self.vault).unwrap()
    }

    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.state.join("memory.sqlite3"), &self.vault).unwrap()
    }

    fn assert_head(&self, version: u64, text: &str) {
        let store = self.store();
        let memories = store.memories(None).unwrap();
        assert_eq!(memories.len(), 1);
        let head = store.head(&memories[0].memory_id).unwrap().unwrap();
        assert_eq!(head.version, version);
        assert_eq!(self.vault.get(&head.body).unwrap(), text.as_bytes());
    }
}

#[test]
fn offline_ack_loss() {
    let f = Fixture::new();
    f.write("A");
    let mut c = f.collector();
    assert_eq!(c.capture(f.root.id()).unwrap().queued, 1);
    let ingress = Connection::open(f.state.join("ingress.sqlite3")).unwrap();
    let event: String = ingress
        .query_row("SELECT event_id FROM outbox", [], |r| r.get(0))
        .unwrap();
    ingress
        .execute_batch(
            "CREATE TRIGGER lose_ack BEFORE UPDATE OF acknowledged ON outbox
        WHEN NEW.acknowledged=1 BEGIN SELECT RAISE(ABORT,'lost confirmation'); END;",
        )
        .unwrap();
    assert!(c.drain().is_err());
    assert_eq!(c.pending().unwrap(), 1);
    f.assert_head(1, "A");
    drop(c);
    ingress.execute_batch("DROP TRIGGER lose_ack").unwrap();
    let mut c = f.collector();
    c.drain().unwrap();
    assert_eq!(c.pending().unwrap(), 0);
    f.assert_head(1, "A");
    let db = f.central();
    let count: u64 = db
        .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let committed: String = db
        .query_row("SELECT event_id FROM events", [], |r| r.get(0))
        .unwrap();
    assert_eq!(committed, event);
}

#[test]
fn locked_central_does_not_lose_captured_intermediate_versions() {
    let f = Fixture::new();
    drop(f.store());
    let db = f.central();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut c = f.collector();
    for value in ["A", "B", "A"] {
        f.write(value);
        assert_eq!(c.capture(f.root.id()).unwrap().queued, 1);
    }
    assert_eq!(c.pending().unwrap(), 3);
    drop(c);
    db.execute_batch("ROLLBACK").unwrap();
    // Drain from the durable snapshots, not the subsequently edited file.
    f.write("newest");
    let mut c = f.collector();
    c.drain().unwrap();
    assert_eq!(c.pending().unwrap(), 0);
    f.assert_head(3, "A");
    assert_eq!(f.history(), ["A", "B", "A"]);
    let (stream, n): (String, u64) = db
        .query_row(
            "SELECT collector_id,source_seq FROM events ORDER BY position DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(n, 3);
    f.store().rebuild().unwrap();
    assert_eq!(f.store().cursor(&stream).unwrap(), 3);
    c.recover().unwrap();
    f.assert_head(4, "newest");
}

#[test]
fn rescan_after_overflow() {
    let f = Fixture::new();
    f.write("start");
    let mut c = f.collector();
    c.capture(f.root.id()).unwrap();
    c.drain().unwrap();
    c.mark_dirty(f.root.id()).unwrap();
    f.write("transient");
    f.write("final");
    drop(c);
    let report = f.collector().recover().unwrap();
    assert!(report.gaps.iter().any(|id| id == f.root.id()));
    f.assert_head(2, "final");
    assert_eq!(f.history(), ["start", "final"]);
}

#[test]
fn repeated_restart() {
    let f = Fixture::new();
    f.write("A");
    f.collector().capture(f.root.id()).unwrap();
    f.write("B");
    for _ in 0..3 {
        let mut c = f.collector();
        c.recover().unwrap();
        assert_eq!(c.pending().unwrap(), 0);
        f.assert_head(2, "B");
        assert_eq!(f.history(), ["A", "B"]);
        f.store().rebuild().unwrap();
    }
}

#[test]
fn missing_intermediate_versions_report_gap() {
    let f = Fixture::new();
    f.write("start");
    {
        let mut c = f.collector();
        c.capture(f.root.id()).unwrap();
        c.drain().unwrap();
    }
    // Both processes were stopped. There is no upstream history.
    f.write("unseen");
    f.write("now");
    let report = f.collector().recover().unwrap();
    assert!(report.gaps.iter().any(|id| id == f.root.id()));
    assert_eq!(f.history(), ["start", "now"]);
    assert!(f.store().search("demo", "unseen").unwrap().is_empty());
}

const PRIVATE: &str = "# hiddenheading\napi_key=unpublishedvalue\n";
fn assert_redacted(data: &[u8]) {
    let hash = Sha256::digest(PRIVATE.as_bytes());
    let hex = format!("{hash:x}");
    let json = serde_json::to_vec(&hash[..]).unwrap();
    for marker in [
        b"hiddenheading".as_slice(),
        b"unpublishedvalue",
        b"privatepath",
        &hash[..],
        hex.as_bytes(),
        &json,
    ] {
        assert!(!data.windows(marker.len()).any(|w| w == marker));
    }
}

#[test]
fn a_locked_stream_does_not_block_an_independent_project() {
    let f = Fixture::new();
    f.write(PRIVATE);
    let other = f._temp.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("ordinary.md"), "fruit").unwrap();
    let r = registry::add(
        &f.state,
        RegisteredRoot::new(Harness::Dsh, "other", &other).unwrap(),
    )
    .unwrap();
    let mut c = f.collector();
    c.capture(f.root.id()).unwrap();
    c.capture(r.id()).unwrap();
    drop(c);
    let locked = Vault::new(&f.state.join("vault"), KEY_ID, Keys(false)).unwrap();
    let mut c = Collector::open(&f.state, &locked).unwrap();
    assert!(matches!(c.drain(), Err(Error::KeyLocked)));
    assert_eq!(c.pending().unwrap(), 1);
    assert_eq!(f.store().memories(Some("other")).unwrap().len(), 1);
    assert_eq!(f.collector().drain().unwrap().delivered, 1);
}

#[test]
fn unlock_retries_a_sealed_queue_without_plaintext_in_ingress() {
    let f = Fixture::new();
    f.write(PRIVATE);
    let locked = Vault::new(&f.state.join("vault"), KEY_ID, Keys(false)).unwrap();
    let mut c = f.collector();
    let observer = Connection::open(f.state.join("ingress.sqlite3")).unwrap();
    c.capture(f.root.id()).unwrap();
    assert_private_queue(&f);
    drop(c);
    let mut retry = Collector::open(&f.state, &locked).unwrap();
    assert!(retry.drain().is_err());
    assert_eq!(retry.pending().unwrap(), 1);
    assert!(f.store().memories(None).unwrap().is_empty());
    drop(retry);
    let mut c = f.collector();
    c.drain().unwrap();
    assert_eq!(c.pending().unwrap(), 0);
    f.assert_head(1, PRIVATE);
    assert!(
        f.store()
            .search("demo", "unpublishedvalue")
            .unwrap()
            .is_empty()
    );
    assert_private_queue(&f);
    drop(c);
    drop(observer);
    assert_redacted(&fs::read(f.state.join("ingress.sqlite3")).unwrap());
}

fn assert_private_queue(f: &Fixture) {
    for filename in ["ingress.sqlite3", "ingress.sqlite3-wal"] {
        assert_redacted(&fs::read(f.state.join(filename)).unwrap());
    }
}

#[test]
fn corrupted_sealed_snapshot_blocks_later_versions_until_restored() {
    let f = Fixture::new();
    f.write(PRIVATE);
    assert_eq!(f.collector().capture(f.root.id()).unwrap().queued, 1);
    let entry = fs::read_dir(f.state.join("vault"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert!(entry.file_name().to_str().unwrap().starts_with("sealed-"));
    let original = fs::read(entry.path()).unwrap();
    let newer = "api_key=synthetic-second";
    f.write(newer);
    assert_eq!(f.collector().capture(f.root.id()).unwrap().queued, 1);
    fs::write(entry.path(), &original[..original.len() / 2]).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            f.collector().recover(),
            Err(Error::AuthenticationFailed)
        ));
        assert_eq!(f.collector().pending().unwrap(), 2);
        assert!(f.store().memories(None).unwrap().is_empty());
    }
    fs::write(entry.path(), original).unwrap();
    assert_eq!(f.collector().recover().unwrap().delivered, 2);
    assert_eq!(f.collector().recover().unwrap().delivered, 0);
    assert_eq!(f.collector().pending().unwrap(), 0);
    assert_eq!(f.history(), [PRIVATE, newer]);
    assert!(f.store().search("demo", "synthetic").unwrap().is_empty());
}

#[test]
fn capture_while_locked_advances_no_sequence_and_reports_a_gap() {
    let f = Fixture::new();
    f.write(PRIVATE);
    let locked = Vault::new(&f.state.join("vault"), KEY_ID, Keys(false)).unwrap();
    let mut c = Collector::open(&f.state, &locked).unwrap();
    assert!(c.capture(f.root.id()).is_err());
    assert_eq!(c.pending().unwrap(), 0);
    drop(c);
    f.write("secret updated");
    let report = f.collector().recover().unwrap();
    assert!(report.gaps.iter().any(|id| id == f.root.id()));
    f.assert_head(1, "secret updated");
    let seq: u64 = f
        .central()
        .query_row("SELECT source_seq FROM events LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(seq, 1);
}
