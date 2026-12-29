mod common;

use chm::{
    collector::Collector,
    reconcile::{open_vault, scan},
    registry,
    store::Store,
};
use common::Fixture;
use rusqlite::Connection;

fn version(db: &Connection) -> i64 {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn v4_upgrade_preserves_existing_history_and_rebuild_does_not_resurrect_forgotten_evidence() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard");
    f.run(&["scan"]);
    let before = f.run(&["audit"]);
    let state = f.dir().join("state");
    let path = state.join("memory.sqlite3");
    let db = Connection::open(&path).unwrap();
    // Keep the real event, binding, cursor and FTS entry, restoring just the v4 schema.
    db.execute_batch("DROP TABLE IF EXISTS load_evidence; PRAGMA user_version=4;")
        .unwrap();
    let vault = open_vault(&state).unwrap();
    let mut store = Store::open(&path, &vault).unwrap();
    assert_eq!(version(&db), 5);
    assert_eq!(store.search("demo", "orchard").unwrap().len(), 1);
    let add = |session: &str| {
        db.execute(
            "INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,
                version,binding_position,kind)
             SELECT r.scope,?1,'external',r.memory_id,b.source_id,r.version,b.position,'tool-read'
             FROM revisions r JOIN bindings b USING(memory_id)",
            [session],
        )
    };
    for bad in [
        "raw session".to_string(),
        "A".repeat(64),
        "a".repeat(63),
        "a".repeat(64) + "\0raw",
    ] {
        assert!(add(&bad).is_err());
    }
    let session = "b".repeat(64);
    assert_eq!(add(&session).unwrap(), 1);
    assert!(add(&session).is_err());
    store.rebuild().unwrap();
    drop(store);
    let mut reopened = Store::open(&path, &vault).unwrap();
    let count = || {
        db.query_row("SELECT count(*) FROM load_evidence", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    assert_eq!(count(), 1);
    db.execute("DELETE FROM load_evidence", []).unwrap();
    reopened.rebuild().unwrap();
    assert_eq!(count(), 0);
    assert_eq!(f.run(&["audit"]), before);
}

#[test]
fn capture_can_refresh_a_v4_binding_before_delivery_upgrades_the_store() {
    let f = Fixture::new();
    let root = f.register("dsh");
    f.replace("dsh/topic.md", b"orchard");
    let state = f.dir().join("state");
    let path = state.join("memory.sqlite3");
    let vault = open_vault(&state).unwrap();
    // Seed the central binding only, leaving the collector's inventory empty.
    let mut store = Store::open(&path, &vault).unwrap();
    scan(&mut store, &registry::list(&state).unwrap().roots).unwrap();
    drop(store);
    let db = Connection::open(&path).unwrap();
    db.execute_batch("DROP TABLE load_evidence; PRAGMA user_version=4;")
        .unwrap();
    std::fs::remove_file(f.dir().join("dsh/topic.md")).unwrap();
    let mut collector = Collector::open(&state, &vault).unwrap();
    assert_eq!(collector.capture(&root).unwrap().queued, 1);
    assert_eq!(version(&db), 4);
    assert_eq!(collector.drain().unwrap().items[0].action, "missing");
    assert_eq!(version(&db), 5);
}

#[test]
fn a_failed_evidence_migration_rolls_back_table_and_version_together() {
    let f = Fixture::new();
    let path = f.dir().join("memory.sqlite3");
    let db = Connection::open(&path).unwrap();
    for migration in [
        include_str!("../migrations/001_core.sql"),
        include_str!("../migrations/002_observations.sql"),
        include_str!("../migrations/003_review.sql"),
        include_str!("../migrations/004_projection.sql"),
    ] {
        db.execute_batch(migration).unwrap();
    }
    db.execute_batch("PRAGMA user_version=4; CREATE INDEX evidence_by_time ON events(position);")
        .unwrap();
    let vault = open_vault(f.dir()).unwrap();
    assert!(Store::open(&path, &vault).is_err());
    assert_eq!(version(&db), 4);
    assert!(db.prepare("SELECT 1 FROM load_evidence").is_err());
    db.execute_batch("DROP INDEX evidence_by_time").unwrap();
    Store::open(&path, &vault).unwrap();
    assert_eq!(version(&db), 5);
}
