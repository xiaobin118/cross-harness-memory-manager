use chm::{
    Error, Result,
    collector::Collector,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    registry,
    store::Store,
    vault::Vault,
};
use std::{fs, path::PathBuf};

struct Keys(bool);
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        assert!(self.0, "export attempted to decrypt a sealed snapshot");
        Ok(DataKey::new([7; 32]))
    }
}
struct Fixture {
    tmp: tempfile::TempDir,
    state: PathBuf,
    vault: Vault<Keys>,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let state = tmp.path().join("state");
        let vault = Vault::new(
            &state.join("vault"),
            "12345678123456781234567812345678",
            Keys(true),
        )
        .unwrap();
        Self { tmp, state, vault }
    }
    fn register(&self, harness: Harness, project: &str, dir: &str) -> RegisteredRoot {
        let path = self.tmp.path().join(dir);
        fs::create_dir(&path).unwrap();
        registry::add(
            &self.state,
            RegisteredRoot::new(harness, project, &path).unwrap(),
        )
        .unwrap()
    }
    fn add(&self, project: &str, text: &str) -> String {
        let root = self.register(Harness::Dsh, project, project);
        fs::write(root.path().join("topic.md"), text).unwrap();
        self.scan(project)
    }
    fn scan(&self, project: &str) -> String {
        Collector::open(&self.state, &self.vault)
            .unwrap()
            .scan(Some(project))
            .unwrap()
            .items
            .remove(0)
            .memory_id
    }
    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.state.join("memory.sqlite3"), &self.vault).unwrap()
    }
}

#[test]
fn foreign_and_unknown_ids_are_indistinguishable() {
    let f = Fixture::new();
    let first = f.add("demo", "only here");
    let other = f.add("other", "from elsewhere");
    let store = f.store();
    let blob = store.head(&first).unwrap().unwrap().body;
    fs::remove_file(f.state.join("vault").join(blob.blob_ref())).unwrap();
    // No selected snapshot may be loaded before resolving the entire scope.
    for id in [other, "absent".into()] {
        assert!(matches!(
            store.context("demo", &[first.clone(), id]),
            Err(Error::Missing)
        ));
    }
    assert!(matches!(
        store.context("demo", &[]),
        Err(Error::InvalidInput)
    ));
    assert!(matches!(
        store.context("demo", &[first]),
        Err(Error::SnapshotMissing)
    ));
}

#[test]
fn sealed_and_unresolved_bodies_never_leave_the_vault() {
    let f = Fixture::new();
    let root = f.register(Harness::Codex, "demo", "cx");
    fs::write(root.path().join("MEMORY.md"), "synthetic-private-marker").unwrap();
    let sealed = f.scan("demo");
    let dsh = f.register(Harness::Dsh, "demo", "dsh");
    let path = dsh.path().join("topic.md");
    fs::write(&path, "ordinary body").unwrap();
    let mut c = Collector::open(&f.state, &f.vault).unwrap();
    let ordinary = c
        .scan(None)
        .unwrap()
        .items
        .into_iter()
        .find(|i| i.memory_id != sealed)
        .unwrap()
        .memory_id;
    fs::write(&path, "new body").unwrap();
    c.capture(dsh.id()).unwrap();
    let locked = Vault::unconfigured(f.state.join("vault"), Keys(false));
    let store = Store::open(&f.state.join("memory.sqlite3"), &locked).unwrap();
    let ids = [sealed, ordinary];
    let report = store.context("demo", &ids).unwrap();
    assert!(report.items.is_empty());
    assert_eq!(report.warnings.len(), 2);
    assert!(report.warnings[0].reasons.contains(&"restricted"));
    assert!(report.warnings[1].reasons.contains(&"pending-input"));
    assert_eq!(c.pending().unwrap(), 1);
    let encoded = serde_json::to_string(&report).unwrap();
    for marker in [
        "synthetic-private-marker",
        "ordinary body",
        "new body",
        "MEMORY.md",
        "blob_ref",
        "topic.md",
    ] {
        assert!(!encoded.contains(marker));
    }
    c.drain().unwrap();
    let updated = store.context("demo", &ids).unwrap();
    assert_eq!(updated.items[0].body, "new body");
    assert_eq!(updated.items[0].version, 2);
}

#[test]
fn explicit_order_and_provenance_survive_restart_without_reopening_sources() {
    let f = Fixture::new();
    let dsh = f.add("demo", "构建缓存\r\n");
    let claude = f.register(Harness::Claude, "demo", "claude");
    fs::write(claude.path().join("shared.md"), "shared ordinary").unwrap();
    let mut c = Collector::open(&f.state, &f.vault).unwrap();
    let shared = c
        .scan(None)
        .unwrap()
        .items
        .into_iter()
        .find(|i| i.memory_id != dsh)
        .unwrap();
    let ids = [shared.memory_id.clone(), dsh, shared.memory_id];
    // The contract is relative to the last successful scan.
    fs::write(claude.path().join("shared.md"), "later unobserved edit").unwrap();
    let report = f.store().context("demo", &ids).unwrap();
    assert!(report.warnings.is_empty());
    assert_eq!(report.items.len(), 2);
    let one = &report.items[0];
    assert_eq!(one.source_id, shared.source_id);
    assert_eq!(one.body, "shared ordinary");
    assert_eq!(one.harness, Harness::Claude);
    assert_eq!(one.rule_version, 1);
    assert!(one.observed_at > 0);
    assert_eq!(report.items[1].body, "构建缓存\r\n");
    assert_eq!(report.items[1].harness, Harness::Dsh);
    assert_eq!(
        serde_json::to_value(&report).unwrap(),
        serde_json::to_value(f.store().context("demo", &ids).unwrap()).unwrap()
    );
}

#[test]
fn ambiguous_root_is_a_warning_in_both_projects() {
    let f = Fixture::new();
    let first = f.add("demo", "local only");
    registry::add(
        &f.state,
        RegisteredRoot::new(Harness::Dsh, "other", &f.tmp.path().join("demo")).unwrap(),
    )
    .unwrap();
    let second = f.scan("other");
    assert_ne!(first, second);
    for (project, mem) in [("demo", first), ("other", second)] {
        let report = f.store().context(project, &[mem]).unwrap();
        assert!(report.items.is_empty());
        assert_eq!(report.warnings[0].reasons, ["unverified-source"]);
    }
}

#[test]
fn an_earlier_hard_link_cannot_leave_the_tracked_body_exportable() {
    for alias in [".alias", "a.md"] {
        let f = Fixture::new();
        let id = f.add("demo", "was ordinary");
        let ids = [id];
        let store = f.store();
        assert_eq!(store.context("demo", &ids).unwrap().items.len(), 1);
        let dir = f.tmp.path().join("demo");
        fs::hard_link(dir.join("topic.md"), dir.join(alias)).unwrap();
        let mut collector = Collector::open(&f.state, &f.vault).unwrap();
        collector.scan(None).unwrap();
        assert!(
            store.search("demo", "ordinary").unwrap().is_empty(),
            "{alias}"
        );
        let report = store.context("demo", &ids).unwrap();
        assert!(report.items.is_empty(), "{alias}");
        assert!(report.warnings[0].reasons.contains(&"restricted"));
        assert!(
            !serde_json::to_string(&report)
                .unwrap()
                .contains("was ordinary")
        );
    }
}

#[test]
fn known_hard_links_block_export_even_when_capture_cannot_unlock_the_key() {
    let f = Fixture::new();
    let ids = [f.add("demo", "was ordinary")];
    let dir = f.tmp.path().join("demo");
    fs::hard_link(dir.join("topic.md"), dir.join("a.md")).unwrap();
    let vault = Vault::unconfigured(f.state.join("vault"), Keys(false));
    let mut collector = Collector::open(&f.state, &vault).unwrap();
    assert!(matches!(collector.scan(None), Err(Error::KeyUnavailable)));
    assert_eq!(collector.pending().unwrap(), 0);
    assert!(f.store().search("demo", "ordinary").unwrap().is_empty());
    let report = f.store().context("demo", &ids).unwrap();
    assert!(report.items.is_empty());
    assert!(report.warnings[0].reasons.contains(&"restricted"));
}

#[test]
fn manager_derived_and_unregistered_heads_are_withheld() {
    let f = Fixture::new();
    let first = f.add("demo", "local only");
    fs::write(f.tmp.path().join("demo/other.md"), "more").unwrap();
    f.scan("demo");
    let mut store = f.store();
    let ids: Vec<_> = store
        .memories(Some("demo"))
        .unwrap()
        .into_iter()
        .map(|m| m.memory_id)
        .collect();
    let plan = store.plan_merge(&ids, None).unwrap();
    store.apply_merge(&plan.plan_id).unwrap();
    let merged = store
        .memories(Some("demo"))
        .unwrap()
        .into_iter()
        .find(|m| !ids.contains(&m.memory_id))
        .unwrap();
    let report = store.context("demo", &[merged.memory_id]).unwrap();
    assert!(report.items.is_empty());
    assert!(report.warnings[0].reasons.contains(&"unverified-source"));
    fs::rename(f.state.join("roots.json"), f.state.join("detached.json")).unwrap();
    let report = store.context("demo", &[first]).unwrap();
    assert!(report.items.is_empty());
    assert!(report.warnings[0].reasons.contains(&"unverified-source"));
}
