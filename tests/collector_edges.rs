use chm::{
    Result,
    collector::Collector,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    registry,
    store::Store,
    vault::Vault,
};
use rusqlite::Connection;
use std::fs;

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([42; 32]))
    }
}

#[test]
fn central_sealing_policy_survives_an_offline_marker_free_edit() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let state = temp.path().join("state");
    let src = temp.path().join("src");
    fs::create_dir(&src).unwrap();
    let root = registry::add(
        &state,
        RegisteredRoot::new(Harness::Dsh, "demo", &src).unwrap(),
    )
    .unwrap();
    let vault = Vault::new(
        &state.join("vault"),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        Keys,
    )
    .unwrap();
    fs::write(src.join("a.md"), "ordinary").unwrap();
    fs::write(src.join("b.md"), "secret parent").unwrap();
    let mut c = Collector::open(&state, &vault).unwrap();
    let items = c.scan(None).unwrap().items;
    let db = state.join("memory.sqlite3");
    let mut store = Store::open(&db, &vault).unwrap();
    let plan = store
        .plan_merge(&[items[1].memory_id.clone()], Some(&items[0].memory_id))
        .unwrap();
    store.apply_merge(&plan.plan_id).unwrap();
    drop(store);
    fs::rename(&db, state.join("offline")).unwrap();
    fs::write(src.join("a.md"), "privateupdate").unwrap();
    c.capture(root.id()).unwrap();
    for entry in fs::read_dir(state.join("vault")).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(13).any(|w| w == b"privateupdate"));
    }
}

#[test]
fn pending_input_blocks_an_old_plan_even_when_target_is_unchanged() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let state = temp.path().join("state");
    let src = temp.path().join("src");
    let target = temp.path().join("target");
    fs::create_dir(&src).unwrap();
    fs::create_dir(&target).unwrap();
    let root = registry::add(
        &state,
        RegisteredRoot::new(Harness::Dsh, "demo", &src).unwrap(),
    )
    .unwrap();
    let claude = registry::add(
        &state,
        RegisteredRoot::new(Harness::Claude, "demo", &target).unwrap(),
    )
    .unwrap();
    let vault = Vault::new(
        &state.join("vault"),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        Keys,
    )
    .unwrap();
    fs::write(src.join("a.md"), "A").unwrap();
    let mut c = Collector::open(&state, &vault).unwrap();
    let mem = c.scan(None).unwrap().items.remove(0).memory_id;
    let mut store = Store::open(&state.join("memory.sqlite3"), &vault).unwrap();
    let id = store.bind(&mem, &claude, "shared.md").unwrap();
    let plan = store.plan(&id, 1, &claude).unwrap();
    fs::write(src.join("a.md"), "B").unwrap();
    c.capture(root.id()).unwrap();
    assert!(store.apply(&plan.plan_id, &claude).is_err());
    assert!(!target.join("shared.md").exists());
}

#[test]
fn offline_edits_do_not_downgrade_a_sealed_branch_after_disappearance() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let state = temp.path().join("state");
    let src = temp.path().join("src");
    fs::create_dir(&src).unwrap();
    let root = registry::add(
        &state,
        RegisteredRoot::new(Harness::Dsh, "demo", &src).unwrap(),
    )
    .unwrap();
    let vault = Vault::new(
        &state.join("vault"),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        Keys,
    )
    .unwrap();
    let file = src.join("test.md");
    fs::write(&file, "secret A").unwrap();
    let mut c = Collector::open(&state, &vault).unwrap();
    c.capture(root.id()).unwrap();
    fs::remove_file(&file).unwrap();
    c.capture(root.id()).unwrap();
    fs::write(&file, "markergone").unwrap();
    c.capture(root.id()).unwrap();
    c.drain().unwrap();
    let store = Store::open(&state.join("memory.sqlite3"), &vault).unwrap();
    assert_eq!(store.memories(None).unwrap()[0].version, 2);
    assert!(!store.memories(None).unwrap()[0].indexed);
    assert!(fs::read_dir(state.join("vault")).unwrap().all(|v| {
        !v.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("plain-")
    }));
}

#[test]
fn prepared_projection_recovery_does_not_import_the_old_baseline_as_a_new_edit() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let state = temp.path().join("state");
    let register = |h, name: &str| {
        let dir = temp.path().join(name);
        fs::create_dir(&dir).unwrap();
        registry::add(&state, RegisteredRoot::new(h, "demo", &dir).unwrap()).unwrap()
    };
    let d = register(Harness::Dsh, "dsh");
    let t = register(Harness::Claude, "target");
    let vault = Vault::new(
        &state.join("vault"),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        Keys,
    )
    .unwrap();
    fs::write(d.path().join("topic.md"), "B").unwrap();
    let mut c = Collector::open(&state, &vault).unwrap();
    let memory = c.scan(None).unwrap().items.remove(0).memory_id;
    let db = state.join("memory.sqlite3");
    let mut store = Store::open(&db, &vault).unwrap();
    let file = t.path().join("shared.md");
    fs::write(&file, "A").unwrap();
    let id = store.bind(&memory, &t, "shared.md").unwrap();
    let plan = store.plan(&id, 1, &t).unwrap();
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch("CREATE TRIGGER stop BEFORE UPDATE OF status ON operations WHEN NEW.status='confirmed' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let err = store.apply(&plan.plan_id, &t).unwrap_err();
    assert_eq!(err.code(), "database", "{err:?}");
    assert_eq!(fs::read(&file).unwrap(), b"B");
    conn.execute_batch("DROP TRIGGER stop").unwrap();
    fs::write(&file, "A").unwrap();
    assert_eq!(c.capture(t.id()).unwrap().queued, 1);
    c.recover().unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"B");
    assert_eq!(c.pending().unwrap(), 0);
    assert_eq!(store.head(&memory).unwrap().unwrap().version, 1);
    assert!(store.conflicts().unwrap().is_empty());
}
