use chm::{
    Result, adapter,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    reconcile::{open_vault, scan},
    store::Store,
    vault::Vault,
};
use std::fs;

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([8; 32]))
    }
}

#[test]
fn codex_can_contribute_without_plaintext_index_or_duplicate_snapshots() {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let path = dir.path().join("MEMORY.md");
    let root = RegisteredRoot::new(Harness::Codex, "p", dir.path()).unwrap();
    let roots = [root];
    fs::write(&path, "mango").unwrap();
    let db = dir.path().join("central.db");
    let locked = open_vault(dir.path()).unwrap();
    let mut store = Store::open(&db, &locked).unwrap();
    assert_eq!(
        scan(&mut store, &roots).unwrap_err().code(),
        "key-unavailable"
    );
    assert!(store.memories(None).unwrap().is_empty());
    drop(store);
    let blobs = dir.path().join("blobs");
    let vault = Vault::new(&blobs, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", Keys).unwrap();
    let mut store = Store::open(&db, &vault).unwrap();
    let first = scan(&mut store, &roots).unwrap().remove(0);
    assert_eq!(first.version, 1);
    assert!(store.search("p", "mango").unwrap().is_empty());
    assert_eq!(scan(&mut store, &roots).unwrap()[0].version, 1);
    assert_eq!(fs::read_dir(&blobs).unwrap().count(), 1);
    fs::write(&path, "plum").unwrap();
    assert_eq!(scan(&mut store, &roots).unwrap()[0].version, 2);
    assert!(!store.summary(&first.memory_id).unwrap().indexed);
    assert_eq!(fs::read(&path).unwrap(), b"plum");
}

#[test]
fn unreadable_edit_and_unavailable_root_are_not_deletions() {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let rootdir = dir.path().join("src");
    fs::create_dir(&rootdir).unwrap();
    let path = rootdir.join("topic.md");
    fs::write(&path, "A").unwrap();
    let roots = [RegisteredRoot::new(Harness::Dsh, "p", &rootdir).unwrap()];
    let vault = open_vault(dir.path()).unwrap();
    let db = dir.path().join("db");
    let mut store = Store::open(&db, &vault).unwrap();
    let item = scan(&mut store, &roots).unwrap().remove(0);
    fs::write(&path, [0xff]).unwrap();
    assert_eq!(scan(&mut store, &roots).unwrap()[0].action, "review");
    assert_eq!(scan(&mut store, &roots).unwrap()[0].version, 1);
    assert_eq!(
        adapter::discover(&roots[0]).unwrap()[0].source_id(),
        &item.source_id
    );
    fs::rename(&rootdir, dir.path().join("offline")).unwrap();
    assert_eq!(
        scan(&mut store, &roots).unwrap_err().code(),
        "root-unavailable"
    );
    let conn = rusqlite::Connection::open(db).unwrap();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        2
    );
}
