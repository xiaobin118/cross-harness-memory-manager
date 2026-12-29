use chm::{
    adapter,
    model::{Harness, RegisteredRoot},
    reconcile::{open_vault, scan},
    store::{Decision, DecisionBatch, Store},
};
use std::fs;

#[test]
fn projection_confirmation_cannot_cross_an_open_conflict() {
    let dir = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let source = dir.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("topic.md"), "one").unwrap();
    let root = RegisteredRoot::new(Harness::Dsh, "p", &source).unwrap();
    let vault = open_vault(dir.path()).unwrap();
    let mut store = Store::open(&dir.path().join("db"), &vault).unwrap();
    let item = scan(&mut store, std::slice::from_ref(&root))
        .unwrap()
        .remove(0);
    let mem = &item.memory_id;
    let a = store.head(mem).unwrap().unwrap().body;
    fs::write(source.join("topic.md"), "next").unwrap();
    let input = adapter::read(&adapter::discover(&root).unwrap()[0]).unwrap();
    let b = vault.put(input).unwrap();
    let conflict = Decision::OpenConflict {
        conflict_id: "conflict".into(),
        base: a.clone(),
        ours: a,
        theirs: b.clone(),
    };
    store
        .commit(
            Some(1),
            DecisionBatch::new("divergence", mem, "p", conflict),
        )
        .unwrap();
    let confirmation = Decision::ConfirmProjection {
        source_id: item.source_id,
        body: b,
    };
    assert!(
        store
            .commit(Some(1), DecisionBatch::new("write", mem, "p", confirmation))
            .is_err()
    );
    assert_eq!(store.open_conflicts(mem).unwrap(), ["conflict"]);
}
