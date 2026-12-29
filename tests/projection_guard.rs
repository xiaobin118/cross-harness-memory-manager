use chm::{
    model::{Harness, RegisteredRoot},
    reconcile::{open_vault, scan},
    review::Choice,
    store::Store,
};
use rusqlite::Connection;
use std::fs;

fn fixture() -> (tempfile::TempDir, RegisteredRoot, String, String) {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    let source = dir.join("source");
    let target = dir.join("target");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(source.join("topic.md"), "canonical").unwrap();
    let source = RegisteredRoot::new(Harness::Dsh, "demo", &source).unwrap();
    let root = RegisteredRoot::new(Harness::Claude, "demo", &target).unwrap();
    let vault = open_vault(dir).unwrap();
    let mut store = Store::open(&dir.join("db"), &vault).unwrap();
    let mem = scan(&mut store, &[source]).unwrap().remove(0).memory_id;
    let binding = store.bind(&mem, &root, "shared.md").unwrap();
    (temp, root, mem, binding)
}

#[test]
fn appeared_file_is_reviewed_and_central_resolution_backs_it_up() {
    let (dir, root, mem, binding) = fixture();
    let vault = open_vault(dir.path()).unwrap();
    let mut store = Store::open(&dir.path().join("db"), &vault).unwrap();
    let target = root.path().join("shared.md");
    let plan = store.plan(&binding, 1, &root).unwrap();
    fs::write(&target, "third").unwrap();
    assert!(store.apply(&plan.plan_id, &root).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"third");
    store.rebuild().unwrap();
    assert!(store.plan(&binding, 1, &root).is_err());
    let conflict = store.conflicts().unwrap().remove(0);
    store
        .resolve(&conflict.conflict_id, &conflict.token, Choice::Central)
        .unwrap();
    let next = store.plan(&binding, 1, &root).unwrap();
    let result = store.apply(&next.plan_id, &root).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"canonical");
    let restore = store.undo(&result.operation_id, &root).unwrap();
    store.apply(&restore.plan_id, &root).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"third");
    assert_eq!(store.head(&mem).unwrap().unwrap().version, 1);
    assert_eq!(scan(&mut store, &[root]).unwrap()[0].action, "unchanged");
}

#[test]
fn modified_policy_cannot_authorize_a_write() {
    let (dir, root, _, binding) = fixture();
    let vault = open_vault(dir.path()).unwrap();
    let db = dir.path().join("db");
    let mut store = Store::open(&db, &vault).unwrap();
    let plan = store.plan(&binding, 1, &root).unwrap();
    Connection::open(&db)
        .unwrap()
        .execute("UPDATE plans SET policy_version=999", [])
        .unwrap();
    assert!(store.apply(&plan.plan_id, &root).is_err());
    assert!(!root.path().join("shared.md").exists());
}
