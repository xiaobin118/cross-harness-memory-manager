use chm::{
    adapter,
    model::{Harness, RegisteredRoot},
    reconcile::{open_vault, scan},
    review::Choice,
    store::{Decision, DecisionBatch, Store},
};
use std::{fs, slice};

#[test]
fn a_new_branch_invalidates_review_and_source_choice_is_explicit() {
    let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
    let dir = temp.path();
    let root = |name: &str| {
        let path = dir.join(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("topic.md"), "A").unwrap();
        RegisteredRoot::new(Harness::Dsh, "p", &path).unwrap()
    };
    let a = root("a");
    let b = root("b");
    let central = root("central");
    let vault = open_vault(dir).unwrap();
    let mut store = Store::open(&dir.join("db"), &vault).unwrap();
    let item = scan(&mut store, slice::from_ref(&a)).unwrap().remove(0);
    let mem = &item.memory_id;
    let get = |r: &RegisteredRoot| adapter::read(&adapter::discover(r).unwrap()[0]).unwrap();
    let input = get(&b);
    let id = input.source_id.clone();
    let body = vault.put(input).unwrap();
    let bind = DecisionBatch::new(
        "bind",
        mem,
        "p",
        Decision::Observe {
            source_id: id.clone(),
            body: body.clone(),
        },
    )
    .and(Decision::ConfirmProjection {
        source_id: id.clone(),
        body,
    });
    store.commit(Some(1), bind).unwrap();
    fs::write(central.path().join("topic.md"), "B").unwrap();
    let edit = DecisionBatch::new(
        "edit",
        mem,
        "p",
        Decision::Revise {
            body: vault.put(get(&central)).unwrap(),
        },
    );
    store.commit(Some(1), edit).unwrap();
    fs::write(a.path().join("topic.md"), "C").unwrap();
    scan(&mut store, slice::from_ref(&a)).unwrap();
    let first = store.conflicts().unwrap().remove(0);
    fs::write(b.path().join("topic.md"), "D").unwrap();
    scan(&mut store, slice::from_ref(&b)).unwrap();
    let key = &first.conflict_id;
    assert!(store.resolve(key, &first.token, Choice::Central).is_err());
    let view = store.conflict(key).unwrap();
    assert_eq!(view.source_ids.len(), 2);
    assert!(
        store
            .resolve(key, &view.token, Choice::Source(None))
            .is_err()
    );
    assert!(
        store
            .resolve(key, &view.token, Choice::Source(Some("bogus".into())))
            .is_err()
    );
    let choice = || Choice::Source(Some(id.as_str().to_owned()));
    let selected = store
        .conflicts()
        .unwrap()
        .into_iter()
        .find(|c| &c.conflict_id != key)
        .unwrap()
        .conflict_id;
    let receipt = store.resolve(key, &view.token, choice()).unwrap();
    assert_eq!(receipt.version, 3);
    store.rebuild().unwrap();
    assert_eq!(store.resolve(key, &view.token, choice()).unwrap(), receipt);
    let audit = serde_json::to_value(store.audit().unwrap()).unwrap();
    let decision = audit.as_array().unwrap().last().unwrap();
    assert_eq!(decision["conflict_id"], *key);
    assert_eq!(decision["selected_conflict_id"], selected);
    let closed = decision["resolved_conflict_ids"].as_array().unwrap();
    assert_eq!(closed.len(), 2);
    for branch in [key, &selected] {
        assert!(closed.iter().any(|v| v == branch));
    }
    assert_eq!(
        vault.get(&store.head(mem).unwrap().unwrap().body).unwrap(),
        b"D"
    );
    assert!(store.conflicts().unwrap().is_empty());
    let db = rusqlite::Connection::open(dir.join("db")).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM projection_intents WHERE position=?1",
            [receipt.position],
            |row| row.get::<_, u64>(0)
        )
        .unwrap(),
        1
    );
    assert!(
        scan(&mut store, &[a, b])
            .unwrap()
            .iter()
            .all(|v| v.action == "unchanged")
    );
}
