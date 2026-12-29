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
use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([13; 32]))
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    state: PathBuf,
    vault: Vault<Keys>,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let state = temp.path().join("state");
        let vault = Vault::new(
            &state.join("vault"),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            Keys,
        )
        .unwrap();
        Self { temp, state, vault }
    }
    fn root(&self, h: Harness, name: &str, p: &str) -> RegisteredRoot {
        let dir = self.temp.path().join(name);
        fs::create_dir(&dir).unwrap();
        registry::add(&self.state, RegisteredRoot::new(h, p, &dir).unwrap()).unwrap()
    }
    fn collector(&self) -> Collector<'_, Keys> {
        Collector::open(&self.state, &self.vault).unwrap()
    }
    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.state.join("memory.sqlite3"), &self.vault).unwrap()
    }
    fn diagnose(&self) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_chm"))
            .current_dir(self.temp.path())
            .args([
                "--state-dir",
                "state",
                "--json",
                "memory",
                "diagnose",
                "--project",
                "demo",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stderr.is_empty());
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["schema_version"], 1);
        for word in [
            "orchard",
            "secret",
            ".md",
            "plaintext_hash",
            "blob_ref",
            "ciphertext_hash",
            "privatefolder",
        ] {
            assert!(!result.to_string().contains(word));
        }
        result["items"].clone()
    }
}

#[test]
fn reports_known_blockers_without_writes() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "privatefolder", "demo");
    let t = f.root(Harness::Claude, "target", "demo");
    let src = d.path().join("source.md");
    let target = t.path().join("shared.md");
    fs::write(&src, "orchard").unwrap();
    let mut c = f.collector();
    let memory = c.scan(None).unwrap().items.remove(0).memory_id;
    let mut store = f.store();
    fs::write(&target, "orchard").unwrap();
    let binding = store.bind(&memory, &t, "shared.md").unwrap();
    let plan = store.plan(&binding, 1, &t).unwrap();
    store.apply(&plan.plan_id, &t).unwrap();
    fs::write(&src, "B").unwrap();
    c.scan(None).unwrap();
    fs::write(&target, "C").unwrap();
    c.scan(None).unwrap();
    fs::write(&src, "offline").unwrap();
    assert_eq!(c.capture(d.id()).unwrap().queued, 1);
    let before = store.audit().unwrap();
    let pending = c.pending().unwrap();
    let view = store.diagnose("demo").unwrap();
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].memory_id, memory);
    assert_eq!(view[0].version, 2);
    assert_eq!(view[0].status, "unresolved");
    assert_eq!(view[0].reasons, ["open-conflict", "pending-input"]);
    assert_eq!(f.diagnose(), serde_json::to_value(&view).unwrap());
    assert_eq!(store.audit().unwrap(), before);
    assert_eq!(fs::read(&target).unwrap(), b"C");
    assert_eq!(c.pending().unwrap(), pending);
}

#[test]
fn selecting_a_source_keeps_its_origin_after_replay() {
    use chm::review::Choice;
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "d", "demo");
    let t = f.root(Harness::Claude, "t", "demo");
    let src = d.path().join("topic.md");
    let target = t.path().join("shared.md");
    fs::write(&src, "orchard").unwrap();
    let mut c = f.collector();
    let mem = c.scan(None).unwrap().items.remove(0).memory_id;
    fs::write(&target, "orchard").unwrap();
    let mut store = f.store();
    let bound = store.bind(&mem, &t, "shared.md").unwrap();
    let plan = store.plan(&bound, 1, &t).unwrap();
    store.apply(&plan.plan_id, &t).unwrap();
    fs::write(&src, "B").unwrap();
    c.scan(None).unwrap();
    fs::write(&target, "C").unwrap();
    c.scan(None).unwrap();
    let conflict = store.conflicts().unwrap().remove(0);
    store
        .resolve(&conflict.conflict_id, &conflict.token, Choice::Source(None))
        .unwrap();
    let view = store.diagnose("demo").unwrap();
    assert_eq!(view[0].status, "candidate");
    assert_eq!(view[0].version, 3);
    store.rebuild().unwrap();
    assert_eq!(view, store.diagnose("demo").unwrap());
}

#[test]
fn duplicates_stay_in_scope() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "privatefolder", "demo");
    let different = f.root(Harness::Dsh, "alias", "demo");
    let other = f.root(Harness::Dsh, "other", "other");
    for path in [
        d.path().join("a.md"),
        d.path().join("b.md"),
        other.path().join("a.md"),
        different.path().join("c.md"),
    ] {
        fs::write(path, "orchard\n").unwrap();
    }
    fs::write(d.path().join("crlf.md"), "orchard\r\n").unwrap();
    let mut c = f.collector();
    c.scan(None).unwrap();
    let store = f.store();
    let view = store.diagnose("demo").unwrap();
    assert_eq!(view.len(), 4);
    assert!(
        view.iter()
            .all(|v| v.status == "candidate" && v.reasons.is_empty())
    );
    let paired: Vec<_> = view
        .iter()
        .filter(|v| !v.duplicate_ids.is_empty())
        .collect();
    assert_eq!(paired.len(), 2);
    assert_eq!(paired[0].duplicate_ids, [paired[1].memory_id.as_str()]);
    assert_eq!(paired[1].duplicate_ids, [paired[0].memory_id.as_str()]);
    assert_eq!(f.diagnose(), serde_json::to_value(&view).unwrap());
    fs::remove_file(d.path().join("a.md")).unwrap();
    fs::write(d.path().join("crlf.md"), [0xff]).unwrap();
    c.scan(None).unwrap();
    let view = store.diagnose("demo").unwrap();
    assert!(view.iter().all(|v| v.duplicate_ids.is_empty()));
    assert!(view.iter().any(|v| v.reasons == ["missing"]));
    assert!(view.iter().any(|v| v.reasons == ["unreadable"]));
}

#[test]
fn only_confirmed_origins_can_be_candidates() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "d", "demo");
    let t = f.root(Harness::Claude, "t", "demo");
    fs::write(d.path().join("topic.md"), "orchard").unwrap();
    let mut c = f.collector();
    let mem = c.scan(None).unwrap().items.remove(0).memory_id;
    let mut store = f.store();
    let target = t.path().join("shared.md");
    store.bind(&mem, &t, "shared.md").unwrap();
    fs::write(&target, "changed").unwrap();
    c.scan(None).unwrap();
    assert_eq!(store.diagnose("demo").unwrap()[0].reasons, ["review"]);
    registry::add(
        &f.state,
        RegisteredRoot::new(Harness::Claude, "other", t.path()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        store.diagnose("demo").unwrap()[0].reasons,
        ["review", "unverified-source"]
    );
    assert!(store.diagnose("other").unwrap().is_empty());
}

#[test]
fn a_second_harness_cannot_bypass_an_ambiguous_claude_root() {
    let f = Fixture::new();
    let root = f.root(Harness::Claude, "shared", "demo");
    fs::write(root.path().join("shared.md"), "orchard").unwrap();
    registry::add(
        &f.state,
        RegisteredRoot::new(Harness::Dsh, "other", root.path()).unwrap(),
    )
    .unwrap();
    f.collector().scan(None).unwrap();
    for project in ["demo", "other"] {
        let view = f.store().diagnose(project).unwrap();
        assert_eq!(view.len(), 1);
        assert_eq!(view[0].reasons, ["unverified-source"]);
    }
}

#[test]
fn rejecting_a_missing_or_unreadable_target_does_not_make_it_readable() {
    for missing in [true, false] {
        let f = Fixture::new();
        let d = f.root(Harness::Dsh, "source", "demo");
        let t = f.root(Harness::Claude, "target", "demo");
        fs::write(d.path().join("topic.md"), "central").unwrap();
        let mem = f.collector().scan(None).unwrap().items.remove(0).memory_id;
        let path = t.path().join("shared.md");
        fs::write(&path, "original").unwrap();
        let mut store = f.store();
        let bound = store.bind(&mem, &t, "shared.md").unwrap();
        let plan = store.plan(&bound, 1, &t).unwrap();
        if missing {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(&path, [0xff]).unwrap();
        }
        assert!(store.apply(&plan.plan_id, &t).is_err());
        let c = store.conflicts().unwrap().remove(0);
        store
            .resolve(&c.conflict_id, &c.token, chm::review::Choice::Central)
            .unwrap();
        let before = store.diagnose("demo").unwrap();
        assert_eq!(before[0].reasons, ["review"]);
        store.rebuild().unwrap();
        assert_eq!(before, store.diagnose("demo").unwrap());
    }
}

#[test]
fn newer_queue_schema_fails_closed() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "src", "demo");
    fs::write(d.path().join("a.md"), "orchard").unwrap();
    f.collector().scan(None).unwrap();
    let db = Connection::open(f.state.join("ingress.sqlite3")).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    assert_eq!(
        f.store().diagnose("demo").unwrap_err().code(),
        "database-incompatible"
    );
}

#[test]
fn unreadable_ingress_is_an_error_not_a_clearance() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "d", "demo");
    fs::write(d.path().join("a.md"), "orchard").unwrap();
    f.collector().scan(None).unwrap();
    let db = Connection::open(f.state.join("ingress.sqlite3")).unwrap();
    db.execute_batch("ALTER TABLE outbox RENAME TO unavailable")
        .unwrap();
    assert_eq!(f.store().diagnose("demo").unwrap_err().code(), "database");
}

#[test]
fn prepared_operation_is_reported_without_recovery() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "d", "demo");
    let t = f.root(Harness::Claude, "t", "demo");
    fs::write(d.path().join("topic.md"), "orchard").unwrap();
    let mem = f.collector().scan(None).unwrap().items.remove(0).memory_id;
    let mut store = f.store();
    fs::write(t.path().join("shared.md"), "orchard").unwrap();
    let id = store.bind(&mem, &t, "shared.md").unwrap();
    let plan = store.plan(&id, 1, &t).unwrap();
    let db = Connection::open(f.state.join("memory.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER stop BEFORE UPDATE OF status ON operations WHEN NEW.status='confirmed' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    assert!(store.apply(&plan.plan_id, &t).is_err());
    db.execute_batch("DROP TRIGGER stop").unwrap();
    let before = store.audit().unwrap();
    assert_eq!(store.diagnose("demo").unwrap()[0].reasons, ["prepared"]);
    assert_eq!(store.audit().unwrap(), before);
}

#[test]
fn sealed_sources_and_unverified_merges_are_never_candidates() {
    let f = Fixture::new();
    let d = f.root(Harness::Dsh, "d", "demo");
    fs::write(d.path().join("a.md"), "orchard").unwrap();
    fs::write(d.path().join("b.md"), "second").unwrap();
    fs::write(d.path().join("c.md"), "secret orchard").unwrap();
    let items = f.collector().scan(None).unwrap().items;
    let mut store = f.store();
    let merge = store
        .plan_merge(
            &[items[0].memory_id.clone(), items[1].memory_id.clone()],
            None,
        )
        .unwrap();
    store.apply_merge(&merge.plan_id).unwrap();
    let db = Connection::open(f.state.join("ingress.sqlite3")).unwrap();
    db.execute(
        "INSERT INTO sealed_sources VALUES(?1)",
        [items[0].source_id.as_str()],
    )
    .unwrap();
    let view = store.diagnose("demo").unwrap();
    assert_eq!(
        view.iter()
            .filter(|v| v.reasons.contains(&"restricted"))
            .count(),
        2
    );
    assert_eq!(
        view.iter()
            .filter(|v| v.reasons.contains(&"unverified-source"))
            .count(),
        1
    );
    assert_eq!(f.diagnose(), serde_json::to_value(view).unwrap());
}
