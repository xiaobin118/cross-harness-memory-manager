use chm::{
    Result,
    adapter::{discover, read},
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    reconcile::{ScanItem, scan},
    store::{Decision, DecisionBatch, Store},
    vault::{BodyRef, Vault},
};
use rusqlite::Connection;
use std::{fs, slice};

struct Keys;

impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([38; 32]))
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    root: RegisteredRoot,
    vault: Vault<Keys>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let path = temp.path().join("项目");
        fs::create_dir(&path).unwrap();
        let root = RegisteredRoot::new(Harness::Dsh, "demo", &path).unwrap();
        fs::write(path.join("topic.md"), "A\n").unwrap();
        let vault = Vault::new(
            &temp.path().join("vault"),
            "0123456789abcdef0123456789abcdef",
            Keys,
        )
        .unwrap();
        Self { temp, root, vault }
    }

    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.temp.path().join("core.db"), &self.vault).unwrap()
    }

    fn db(&self) -> Connection {
        Connection::open(self.temp.path().join("core.db")).unwrap()
    }

    fn events(&self) -> u64 {
        self.db()
            .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap()
    }

    // Reopen on each scan to catch accidental reliance on a process-local cache.
    fn scan(&self) -> ScanItem {
        let mut items = scan(&mut self.store(), slice::from_ref(&self.root)).unwrap();
        assert_eq!(items.len(), 1);
        items.remove(0)
    }

    fn local(&self, text: &str) {
        let path = self.root.path();
        fs::write(path.join("save.tmp"), text).unwrap();
        fs::rename(path.join("save.tmp"), path.join("topic.md")).unwrap();
    }

    fn central_edit(&self, memory_id: &str) {
        let path = self.temp.path().join("other");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("other.md"), "B\n").unwrap();
        let root = RegisteredRoot::new(Harness::Dsh, "demo", &path).unwrap();
        let body = self
            .vault
            .put(read(&discover(&root).unwrap()[0]).unwrap())
            .unwrap();
        let batch = DecisionBatch::new("central", memory_id, "demo", Decision::Revise { body });
        assert_eq!(self.store().commit(Some(1), batch).unwrap().version, 2);
    }

    fn assert_head(&self, id: &str, version: u64, bytes: &[u8]) {
        let head = self.store().head(id).unwrap().unwrap();
        assert_eq!(head.version, version);
        assert_eq!(self.vault.get(&head.body).unwrap(), bytes);
    }
}

#[test]
fn first_scan_upgrades_an_observed_source_and_replays_the_same_binding() {
    let f = Fixture::new();
    let db = f.db();
    db.execute_batch(include_str!("../migrations/001_core.sql"))
        .unwrap();
    db.execute_batch("PRAGMA user_version=1").unwrap();
    let input = read(&discover(&f.root).unwrap()[0]).unwrap();
    let source_id = input.source_id.clone();
    let body = f.vault.put(input).unwrap();
    let batch = DecisionBatch::new(
        "seed",
        "existing",
        "demo",
        Decision::Revise { body: body.clone() },
    )
    .and(Decision::Observe {
        source_id: source_id.clone(),
        body: body.clone(),
    })
    .and(Decision::ConfirmProjection { source_id, body });
    let mut store = f.store();
    store.commit(None, batch).unwrap();
    assert_eq!(f.scan().memory_id, "existing");
    store.rebuild().unwrap();
    assert_eq!(f.scan().action, "unchanged");
    f.local("next");
    assert_eq!(f.scan().version, 2);
    assert_eq!(store.memories(None).unwrap().len(), 1);
}

#[test]
fn a_gap_cannot_downgrade_a_sealed_conflict_to_plaintext() {
    let f = Fixture::new();
    let first = f.scan();
    f.central_edit(&first.memory_id);
    f.local("secret C");
    assert_eq!(f.scan().action, "conflict");
    fs::remove_file(f.root.path().join("topic.md")).unwrap();
    assert_eq!(f.scan().action, "missing");
    f.store().rebuild().unwrap();
    f.local("C");
    assert_eq!(f.scan().action, "conflict");
    let reference: String = f
        .db()
        .query_row(
            "SELECT theirs FROM conflicts WHERE status='open'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let body: BodyRef = serde_json::from_str(&reference).unwrap();
    assert!(body.indexable().is_none());
    assert_eq!(f.vault.get(&body).unwrap(), b"C");
    assert_eq!(f.scan().action, "unchanged");
}

#[test]
fn different_edits_retain_three_snapshots_once_after_rebuild() {
    let f = Fixture::new();
    let initial = f.scan();
    f.central_edit(&initial.memory_id);
    f.local("C\n");
    let conflict = f.scan();
    assert_eq!(conflict.action, "conflict");
    assert_eq!(conflict.version, 2);
    let events = f.events();
    f.store().rebuild().unwrap();
    f.scan();
    assert_eq!(f.events(), events);
    assert_eq!(
        f.store().open_conflicts(&initial.memory_id).unwrap().len(),
        1
    );
    let refs: [String; 3] = f
        .db()
        .query_row(
            "SELECT base, ours, theirs FROM conflicts WHERE memory_id=?1 AND status='open'",
            [&initial.memory_id],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]),
        )
        .unwrap();
    for (reference, expected) in refs.iter().zip([b"A\n", b"B\n", b"C\n"]) {
        let body: BodyRef = serde_json::from_str(reference).unwrap();
        assert_eq!(f.vault.get(&body).unwrap(), expected);
    }
    f.assert_head(&initial.memory_id, 2, b"B\n");
    assert_eq!(fs::read(f.root.path().join("topic.md")).unwrap(), b"C\n");
}

#[test]
fn local_edits_including_a_return_to_a_previous_value_are_distinct() {
    let f = Fixture::new();
    let initial = f.scan();
    assert_eq!(initial.action, "created");
    assert_eq!(initial.version, 1);
    for (version, text) in [(2, "B\n"), (3, "A\n")] {
        f.local(text);
        let edit = f.scan();
        assert_eq!(edit.action, "adopted");
        assert_eq!(edit.source_id, initial.source_id);
        assert_eq!(edit.memory_id, initial.memory_id);
        assert_eq!(edit.version, version);
        f.assert_head(&edit.memory_id, version, text.as_bytes());
        let events = f.events();
        assert_eq!(f.scan().action, "unchanged");
        assert_eq!(f.events(), events);
    }
}

#[test]
fn central_only_edit_is_a_candidate_and_never_writes_the_source() {
    let f = Fixture::new();
    let initial = f.scan();
    f.central_edit(&initial.memory_id);
    let candidate = f.scan();
    assert_eq!(candidate.action, "projection");
    assert_eq!(candidate.version, 2);
    let events = f.events();
    f.scan();
    assert_eq!(f.events(), events);
    f.assert_head(&initial.memory_id, 2, b"B\n");
    assert_eq!(fs::read(f.root.path().join("topic.md")).unwrap(), b"A\n");
    // Merely proposing a projection must not move the common baseline.
    f.local("C\n");
    assert_eq!(f.scan().action, "conflict");
}

#[test]
fn equal_edits_confirm_the_binding_and_keep_its_exact_rendered_bytes() {
    let f = Fixture::new();
    let initial = f.scan();
    f.central_edit(&initial.memory_id);
    f.local("B\r\n");
    let agreed = f.scan();
    assert_eq!(agreed.action, "confirmed");
    f.assert_head(&initial.memory_id, 2, b"B\n");
    let baseline: String = f
        .db()
        .query_row(
            "SELECT baseline FROM bindings WHERE source_id=?1 AND version=2",
            [initial.source_id.as_str()],
            |row| row.get(0),
        )
        .unwrap();
    let reference: BodyRef = serde_json::from_str(&baseline).unwrap();
    assert_eq!(f.vault.get(&reference).unwrap(), b"B\r\n");
    let events = f.events();
    f.store().rebuild().unwrap();
    f.scan();
    assert_eq!(f.events(), events);
    f.local("C\r\n");
    assert_eq!(f.scan().action, "adopted");
    f.assert_head(&initial.memory_id, 3, b"C\r\n");
}

#[test]
fn missing_item_is_reported_once_without_erasing_history() {
    let f = Fixture::new();
    let initial = f.scan();
    let before = f.events();
    fs::remove_file(f.root.path().join("topic.md")).unwrap();
    let missing = f.scan();
    assert_eq!(missing.action, "missing");
    assert_eq!(missing.memory_id, initial.memory_id);
    assert_eq!(missing.source_id, initial.source_id);
    assert_eq!(f.events(), before + 1);
    f.store().rebuild().unwrap();
    scan(&mut f.store(), slice::from_ref(&f.root)).unwrap();
    assert_eq!(f.events(), before + 1);
    f.assert_head(&initial.memory_id, 1, b"A\n");
}

#[test]
fn unavailable_root_does_not_imply_item_deletion() {
    let f = Fixture::new();
    let initial = f.scan();
    let before = f.events();
    fs::rename(f.root.path(), f.temp.path().join("offline")).unwrap();
    assert!(matches!(
        scan(&mut f.store(), slice::from_ref(&f.root)),
        Err(chm::Error::RootUnavailable)
    ));
    assert_eq!(f.events(), before);
    f.assert_head(&initial.memory_id, 1, b"A\n");
}

#[test]
fn read_only_codex_edits_are_sealed_and_deduplicated_across_restarts() {
    let f = Fixture::new();
    let path = f.temp.path().join("codex");
    fs::create_dir(&path).unwrap();
    let source = path.join("MEMORY.md");
    let root = RegisteredRoot::new(Harness::Codex, "demo", &path).unwrap();
    let observe = || {
        scan(&mut f.store(), slice::from_ref(&root))
            .unwrap()
            .remove(0)
    };
    fs::write(&source, "first").unwrap();
    let initial = observe();
    fs::write(&source, "second").unwrap();
    let edit = observe();
    assert_eq!(edit.action, "adopted");
    assert_eq!(edit.memory_id, initial.memory_id);
    let events = f.events();
    f.store().rebuild().unwrap();
    assert_eq!(observe().action, "unchanged");
    assert_eq!(f.events(), events);
    f.assert_head(&initial.memory_id, 2, b"second");
    let store = f.store();
    let head = store.head(&initial.memory_id).unwrap().unwrap();
    assert!(matches!(head.body, BodyRef::Sensitive(_)));
    assert!(store.search("demo", "second").unwrap().is_empty());
    assert_eq!(fs::read(source).unwrap(), b"second");
}

#[test]
fn equal_files_without_explicit_binding_keep_independent_histories() {
    let f = Fixture::new();
    let initial = f.scan();
    let mut others = Vec::new();
    for project in ["demo", "another"] {
        let path = f.temp.path().join(project);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("topic.md"), "A\n").unwrap();
        others.push(RegisteredRoot::new(Harness::Dsh, project, &path).unwrap());
    }
    let items = scan(&mut f.store(), &others).unwrap();
    assert_eq!(items.len(), 2);
    assert_ne!(items[0].memory_id, items[1].memory_id);
    for item in &items {
        assert_eq!(item.action, "created");
        assert_ne!(item.memory_id, initial.memory_id);
        assert_ne!(item.source_id, initial.source_id);
    }
    f.local("B\n");
    f.scan();
    assert_eq!(f.store().search("demo", "B").unwrap(), [initial.memory_id]);
    assert!(f.store().search("another", "B").unwrap().is_empty());
    for item in items {
        f.assert_head(&item.memory_id, 1, b"A\n");
    }
}
