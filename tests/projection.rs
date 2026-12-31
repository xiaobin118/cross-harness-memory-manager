#[path = "common/age.rs"]
mod age;

use chm::{
    Result,
    keys::{DataKey, KeyProvider},
    model::{Harness, RegisteredRoot},
    reconcile::scan,
    store::Store,
    vault::Vault,
};
use rusqlite::Connection;
use std::{fs, path::PathBuf, slice};

struct Keys;
impl KeyProvider for Keys {
    fn unlock(&self, _: &str) -> Result<DataKey> {
        Ok(DataKey::new([41; 32]))
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    dsh: RegisteredRoot,
    claude: RegisteredRoot,
    memory: String,
    binding: String,
    vault: Vault<Keys>,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
        let root = |harness, name: &str| {
            let path = temp.path().join(name);
            fs::create_dir(&path).unwrap();
            RegisteredRoot::new(harness, "demo", &path).unwrap()
        };
        let dsh = root(Harness::Dsh, "dsh");
        let claude = root(Harness::Claude, "项目");
        fs::write(dsh.path().join("topic.md"), "A\r\n").unwrap();
        let vault = Vault::new(
            &temp.path().join("vault"),
            "0123456789abcdef0123456789abcdef",
            Keys,
        )
        .unwrap();
        let mut store = Store::open(&temp.path().join("memory.sqlite3"), &vault).unwrap();
        let memory = scan(&mut store, slice::from_ref(&dsh))
            .unwrap()
            .remove(0)
            .memory_id;
        let binding = store.bind(&memory, &claude, "shared.md").unwrap();
        drop(store);
        Self {
            temp,
            dsh,
            claude,
            memory,
            binding,
            vault,
        }
    }

    fn store(&self) -> Store<'_, Keys> {
        Store::open(&self.temp.path().join("memory.sqlite3"), &self.vault).unwrap()
    }

    fn db(&self) -> Connection {
        Connection::open(self.temp.path().join("memory.sqlite3")).unwrap()
    }

    fn target(&self) -> PathBuf {
        self.claude.path().join("shared.md")
    }

    fn plan(&self, version: u64) -> String {
        self.store()
            .plan(&self.binding, version, &self.claude)
            .unwrap()
            .plan_id
    }

    fn update(&self) {
        fs::write(self.dsh.path().join("topic.md"), "B\n").unwrap();
        let edit = scan(&mut self.store(), slice::from_ref(&self.dsh))
            .unwrap()
            .remove(0);
        assert_eq!(edit.memory_id, self.memory);
        assert_eq!(edit.version, 2);
    }

    fn apply_initial(&self) {
        let plan = self.plan(1);
        assert!(self.store().apply(&plan, &self.claude).unwrap().changed);
        assert_eq!(fs::read(self.target()).unwrap(), b"A\r\n");
    }

    fn status(&self, plan: &str) -> String {
        self.db()
            .query_row(
                "SELECT status FROM operations WHERE plan_id=?1",
                [plan],
                |r| r.get(0),
            )
            .unwrap()
    }

    // Reopen the store for every call. A failed final SQLite transaction must
    // leave the file published and the durable operation ready for recovery.
    fn interrupt_confirmation(&self) -> String {
        self.apply_initial();
        self.update();
        let plan = self.plan(2);
        let db = self.db();
        db.execute_batch(
            "CREATE TRIGGER stop_confirm BEFORE UPDATE OF status ON operations
             WHEN NEW.status='confirmed' BEGIN SELECT RAISE(ABORT,'stop after replace'); END;",
        )
        .unwrap();
        assert!(self.store().apply(&plan, &self.claude).is_err());
        assert_eq!(fs::read(self.target()).unwrap(), b"B\n");
        assert_eq!(self.status(&plan), "prepared");
        db.execute_batch("DROP TRIGGER stop_confirm").unwrap();
        plan
    }

    fn events(&self) -> u64 {
        self.db()
            .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
            .unwrap()
    }
}

#[test]
fn observed_deletion_requires_a_fresh_create_plan() {
    let f = Fixture::new();
    f.apply_initial();
    let prior = f.plan(1);
    fs::remove_file(f.target()).unwrap();
    scan(&mut f.store(), slice::from_ref(&f.claude)).unwrap();
    assert!(f.store().apply(&prior, &f.claude).is_err());
    let new = f.store().plan(&f.binding, 1, &f.claude).unwrap();
    assert_eq!(new.action, "create");
    assert!(!f.target().exists());
    f.store().apply(&new.plan_id, &f.claude).unwrap();
}

#[test]
fn denied_sealed_backup_cannot_be_overwritten() {
    let f = Fixture::new();
    f.apply_initial();
    f.update();
    fs::write(f.target(), "secret branch").unwrap();
    let mut store = f.store();
    scan(&mut store, slice::from_ref(&f.claude)).unwrap();
    let case = store.conflicts().unwrap().remove(0);
    store
        .resolve(&case.conflict_id, &case.token, chm::review::Choice::Central)
        .unwrap();
    assert!(store.plan(&f.binding, 2, &f.claude).is_err());
    assert_eq!(fs::read(f.target()).unwrap(), b"secret branch");
}

#[test]
fn unsupported_replacement_frees_the_prepared_fence_without_overwriting() {
    let f = Fixture::new();
    let plan = f.interrupt_confirmation();
    fs::write(f.target(), [0xff, 0xfe]).unwrap();
    assert!(f.store().apply(&plan, &f.claude).is_err());
    assert_eq!(f.status(&plan), "rejected");
    f.store().rebuild().unwrap();
    assert_eq!(f.store().open_conflicts(&f.memory).unwrap().len(), 1);
    assert!(f.store().plan(&f.binding, 2, &f.claude).is_err());
    fs::write(f.dsh.path().join("topic.md"), "D").unwrap();
    scan(&mut f.store(), slice::from_ref(&f.dsh)).unwrap();
    assert_eq!(fs::read(f.target()).unwrap(), [0xff, 0xfe]);
}

#[test]
fn noop_confirmation_does_not_consume_the_previous_undo() {
    let f = Fixture::new();
    let first = f.store().apply(&f.plan(1), &f.claude).unwrap();
    assert!(!f.store().apply(&f.plan(1), &f.claude).unwrap().changed);
    f.store().rebuild().unwrap();
    f.store().undo(&first.operation_id, &f.claude).unwrap();
}

#[test]
fn apply_then_observe_once() {
    let f = Fixture::new();
    let roots = [f.dsh.clone(), f.claude.clone()];
    for root in &roots {
        chm::registry::add(f.temp.path(), root.clone()).unwrap();
    }
    // Put v1 in an older recency bucket. A projection accidentally refreshing
    // its observation would otherwise pass when both events occur in one second.
    age::revisions(f.temp.path(), 10);
    let curation = || {
        let view = serde_json::to_value(f.store().curate("demo").unwrap()).unwrap();
        assert_eq!(view["items"].as_array().unwrap().len(), 1);
        let item = &view["items"][0];
        assert_eq!(item["memory_id"], f.memory);
        assert_eq!(item["version"], 1);
        assert_eq!(item["tool_sessions"], 0);
        assert!(item.get("last_tool_read_at").unwrap().is_null());
        (
            item["observed_at"].as_i64().unwrap(),
            item["importance"].as_u64().unwrap(),
        )
    };
    let before = curation();
    let plan = f.plan(1);
    let diff = f.store().projection_diff(&plan, &f.claude).unwrap();
    assert_eq!(diff.plan.plan_id, plan);
    assert_eq!(diff.plan.memory_id, f.memory);
    assert_eq!(diff.plan.binding_id, f.binding);
    assert_eq!(diff.before, None);
    assert_eq!(diff.after.as_deref(), Some("A\r\n"));
    assert!(!f.target().exists());
    let first = f.store().apply_exportable(&plan, &f.claude).unwrap();
    assert!(first.changed);
    assert_eq!(first.version, 1);
    assert_eq!(first.operation_id, format!("op-{plan}"));
    assert_eq!(fs::read(f.target()).unwrap(), b"A\r\n");
    let check = || {
        let rows = f.store().load_status("demo", None).unwrap();
        assert_eq!(rows.len(), 2);
        let origin = rows.iter().find(|r| r.harness == Harness::Dsh).unwrap();
        let target = rows.iter().find(|r| r.harness == Harness::Claude).unwrap();
        assert_ne!(origin.source_id, target.source_id);
        assert_eq!(target.source_id, f.binding);
        assert!(origin.publication_plan_id.is_none());
        assert_eq!(target.publication_plan_id.as_ref(), Some(&plan));
        assert_eq!(target.binding_position, first.position);
        assert_eq!(target.file_published, "confirmed");
        for row in rows {
            assert_eq!(row.memory_id, f.memory);
            assert_eq!(row.version, 1);
            assert_eq!(row.session_loaded, "unknown");
            assert_eq!(row.tool_read, "unknown");
            assert_eq!(row.recorded_sessions, 0);
            assert_eq!(row.authenticated_sessions, 0);
        }
        assert_eq!(curation(), before);
    };
    let count = f.events();
    for pass in 0..2 {
        if pass == 1 {
            f.store().rebuild().unwrap();
        }
        let items = scan(&mut f.store(), &roots).unwrap();
        assert_eq!(items.len(), 2);
        assert_ne!(items[0].source_id, items[1].source_id);
        assert_eq!(items[1].source_id.as_str(), f.binding);
        for item in items {
            assert_eq!(item.version, 1);
            assert_eq!(item.memory_id, f.memory);
        }
        check();
    }
    let retry = f.store().apply_exportable(&plan, &f.claude).unwrap();
    assert_eq!(retry, first);
    check();
    assert_eq!(f.events(), count);
    assert!(f.store().open_conflicts(&f.memory).unwrap().is_empty());
}

#[test]
fn reject_changed_target() {
    let f = Fixture::new();
    f.apply_initial();
    f.update();
    let plan = f.plan(2);
    fs::write(f.target(), "C").unwrap();
    assert!(f.store().apply(&plan, &f.claude).is_err());
    assert_eq!(fs::read(f.target()).unwrap(), b"C");
    assert_eq!(f.store().open_conflicts(&f.memory).unwrap().len(), 1);
    assert_eq!(f.store().head(&f.memory).unwrap().unwrap().version, 2);
}

#[test]
fn crash_after_replace() {
    let f = Fixture::new();
    let plan = f.interrupt_confirmation();
    f.store().rebuild().unwrap();
    assert_eq!(f.status(&plan), "prepared");
    let result = f.store().apply(&plan, &f.claude).unwrap();
    assert_eq!(result.version, 2);
    assert_eq!(f.status(&plan), "confirmed");
    assert_eq!(
        f.store().apply(&plan, &f.claude).unwrap().position,
        result.position
    );
}

#[test]
fn undo_rejects_newer_edit() {
    for edited_before_preview in [true, false] {
        let f = Fixture::new();
        f.apply_initial();
        f.update();
        let result = f.store().apply(&f.plan(2), &f.claude).unwrap();
        if edited_before_preview {
            fs::write(f.target(), "newer").unwrap();
            assert!(f.store().undo(&result.operation_id, &f.claude).is_err());
        } else {
            let reverse = f.store().undo(&result.operation_id, &f.claude).unwrap();
            fs::write(f.target(), "newer").unwrap();
            assert!(f.store().apply(&reverse.plan_id, &f.claude).is_err());
        }
        assert_eq!(fs::read(f.target()).unwrap(), b"newer");
    }
}

#[test]
fn no_op_when_target_already_matches() {
    let f = Fixture::new();
    f.apply_initial();
    let plan = f.plan(1);
    let file = fs::File::open(f.target()).unwrap();
    let before = file.metadata().unwrap().modified().unwrap();
    let result = f.store().apply(&plan, &f.claude).unwrap();
    assert!(!result.changed);
    assert_eq!(
        fs::metadata(f.target()).unwrap().modified().unwrap(),
        before
    );
    assert_eq!(fs::read(f.target()).unwrap(), b"A\r\n");
}

#[test]
fn plan_cannot_follow_a_changed_version_or_parent() {
    for swap_parent in [true, false] {
        let f = Fixture::new();
        let plan = f.plan(1);
        if swap_parent {
            fs::rename(f.claude.path(), f.temp.path().join("old")).unwrap();
            fs::create_dir(f.claude.path()).unwrap();
        } else {
            f.update();
            assert!(f.store().plan(&f.binding, 1, &f.claude).is_err());
        }
        assert!(f.store().apply(&plan, &f.claude).is_err());
        assert!(!f.target().exists());
    }
}

#[test]
fn only_bound_same_scope_manager_owned_targets_are_eligible() {
    let f = Fixture::new();
    let mut store = f.store();
    let other_path = f.temp.path().join("other");
    fs::create_dir(&other_path).unwrap();
    let another = RegisteredRoot::new(Harness::Claude, "demo", &other_path).unwrap();
    let foreign = RegisteredRoot::new(Harness::Claude, "foreign", &other_path).unwrap();
    assert!(store.bind(&f.memory, &foreign, "shared.md").is_err());
    assert!(store.bind(&f.memory, &f.dsh, "shared.md").is_err());
    for path in ["../shared.md", "other.md", "MEMORY.md"] {
        assert!(store.bind(&f.memory, &another, path).is_err());
    }
    let plan = f.plan(1);
    for root in [&another, &foreign, &f.dsh] {
        assert!(store.plan(&f.binding, 1, root).is_err());
        assert!(store.apply(&plan, root).is_err());
        assert!(!root.path().join("shared.md").exists());
    }
    assert!(!f.target().exists());
}

#[test]
fn replay_and_undo_restore_backup_without_advancing_the_head() {
    let f = Fixture::new();
    f.apply_initial();
    f.update();
    let plan = f.plan(2);
    let write = f.store().apply(&plan, &f.claude).unwrap();
    f.store().rebuild().unwrap();
    let backup: String = f
        .db()
        .query_row(
            "SELECT backup_ref FROM operations WHERE operation_id=?1",
            [&write.operation_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        f.vault
            .get(&serde_json::from_str(&backup).unwrap())
            .unwrap(),
        b"A\r\n"
    );
    let reverse = f.store().undo(&write.operation_id, &f.claude).unwrap();
    assert_eq!(fs::read(f.target()).unwrap(), b"B\n");
    f.store().rebuild().unwrap();
    let undone = f.store().apply(&reverse.plan_id, &f.claude).unwrap();
    assert!(undone.changed);
    assert_eq!(fs::read(f.target()).unwrap(), b"A\r\n");
    scan(&mut f.store(), slice::from_ref(&f.claude)).unwrap();
    let head = f.store().head(&f.memory).unwrap().unwrap();
    assert_eq!(head.version, 2);
    assert_eq!(f.vault.get(&head.body).unwrap(), b"B\n");
    assert!(f.store().open_conflicts(&f.memory).unwrap().is_empty());
}

#[test]
fn undoing_creation_restores_absence() {
    let f = Fixture::new();
    let write = f.store().apply(&f.plan(1), &f.claude).unwrap();
    let reverse = f.store().undo(&write.operation_id, &f.claude).unwrap();
    assert!(f.target().exists());
    f.store().apply(&reverse.plan_id, &f.claude).unwrap();
    assert!(!f.target().exists());
    f.store().rebuild().unwrap();
    f.store().apply(&reverse.plan_id, &f.claude).unwrap();
    assert!(!f.target().exists());
    assert_eq!(f.store().head(&f.memory).unwrap().unwrap().version, 1);
}

#[test]
fn prepared_write_can_retry_only_the_exact_backup() {
    for baseline in [true, false] {
        let f = Fixture::new();
        let plan = f.interrupt_confirmation();
        // The alternate LF rendering is semantically equal to A but is not
        // the CRLF baseline reviewed before the interrupted operation.
        fs::write(f.target(), if baseline { "A\r\n" } else { "A\n" }).unwrap();
        let result = f.store().apply(&plan, &f.claude);
        if baseline {
            result.unwrap();
            assert_eq!(fs::read(f.target()).unwrap(), b"B\n");
        } else {
            assert!(result.is_err());
            assert_eq!(fs::read(f.target()).unwrap(), b"A\n");
            assert_eq!(f.store().open_conflicts(&f.memory).unwrap().len(), 1);
        }
    }
}

#[test]
fn unapproved_sensitive_revision_never_reaches_the_target() {
    let f = Fixture::new();
    fs::write(f.dsh.path().join("topic.md"), "secret synthetic-marker").unwrap();
    let edit = scan(&mut f.store(), slice::from_ref(&f.dsh))
        .unwrap()
        .remove(0);
    assert_eq!(edit.version, 2);
    assert!(!f.store().summary(&f.memory).unwrap().indexed);
    let mut store = f.store();
    if let Ok(plan) = store.plan(&f.binding, 2, &f.claude) {
        assert!(store.apply(&plan.plan_id, &f.claude).is_err());
    }
    assert!(!f.target().exists());
}
