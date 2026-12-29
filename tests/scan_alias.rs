use chm::{
    model::{Harness, RegisteredRoot},
    reconcile::{open_vault, scan},
    store::Store,
};
use rusqlite::Connection;
use std::{fs, slice};

#[test]
fn a_second_name_outside_codex_cannot_import_its_plaintext() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let codex = temp.path().join("codex");
    let dsh = temp.path().join("dsh");
    fs::create_dir(&codex).unwrap();
    fs::create_dir(&dsh).unwrap();
    let content = codex.join("raw_memories.md");
    fs::write(&content, "orchard").unwrap();
    fs::hard_link(&content, dsh.join("topic.md")).unwrap();
    let vault = open_vault(temp.path()).unwrap();
    let mut store = Store::open(&temp.path().join("memory.db"), &vault).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "demo", &dsh).unwrap();
    assert_eq!(
        scan(&mut store, &[root]).unwrap_err().code(),
        "key-unavailable"
    );
    assert!(store.memories(None).unwrap().is_empty());
    assert!(!temp.path().join("vault").exists());
}

#[test]
fn hard_link_sorting_before_a_tracked_topic_does_not_imply_deletion() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path().join("source");
    fs::create_dir(&dir).unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "demo", &dir).unwrap();
    let topic = dir.join("topic.md");
    fs::write(&topic, b"ordinary").unwrap();
    let vault = open_vault(temp.path()).unwrap();
    let path = temp.path().join("core.db");
    let mut store = Store::open(&path, &vault).unwrap();
    let initial = scan(&mut store, slice::from_ref(&root)).unwrap();
    assert_eq!(initial.len(), 1);
    let db = Connection::open(path).unwrap();
    let event_count = || {
        db.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, u64>(0))
            .unwrap()
    };
    let before = event_count();
    fs::hard_link(&topic, dir.join(".alias")).unwrap();
    let next = scan(&mut store, slice::from_ref(&root)).unwrap();
    assert!(next.iter().all(|item| item.action != "missing"), "{next:?}");
    assert_eq!(event_count(), before);
    fs::remove_file(topic).unwrap();
    let deleted = scan(&mut store, &[root]).unwrap();
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].source_id, initial[0].source_id);
    assert_eq!(deleted[0].action, "missing");
    assert_eq!(event_count(), before + 1);
}
