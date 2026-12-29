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

fn restore_v4(db: &Connection) {
    db.execute_batch(
        "DROP TABLE load_evidence; DROP TABLE IF EXISTS evidence_agents; PRAGMA user_version=4;",
    )
    .unwrap();
}

#[test]
fn reopening_a_v6_store_adds_the_binding_lookup_without_changing_history() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard");
    f.run(&["scan"]);
    let before = f.run(&["audit"]);
    let db = Connection::open(f.dir().join("state/memory.sqlite3")).unwrap();
    db.execute_batch(
        "DROP INDEX IF EXISTS bindings_by_memory;
                      ALTER TABLE evidence_agents DROP COLUMN last_termination;
                      PRAGMA user_version=6;",
    )
    .unwrap();
    assert_eq!(version(&db), 6);
    assert_eq!(f.run(&["audit"]), before);
    assert_eq!(version(&db), 7);
    let column: String = db
        .query_row(
            "SELECT name FROM pragma_index_info('bindings_by_memory') WHERE seqno=0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(column, "memory_id");
}

#[test]
fn read_only_cursor_never_upgrades_v6_and_migration_preserves_prior_success() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard");
    f.run(&["scan"]);
    let state = f.dir().join("state");
    let path = state.join("memory.sqlite3");
    let db = Connection::open(&path).unwrap();
    let id = "a".repeat(32);
    db.execute(
        "INSERT INTO evidence_agents(scope,agent_id,root_id,public_key,last_seq,last_digest)
                SELECT scope,?1,?2,zeroblob(32),8,zeroblob(32) FROM revisions LIMIT 1",
        [id.clone(), "b".repeat(64)],
    )
    .unwrap();
    let vault = open_vault(&state).unwrap();
    // If the column already exists but the version is wrong, fail safely.
    db.execute_batch("PRAGMA user_version=6").unwrap();
    assert!(Store::open(&path, &vault).is_err());
    assert_eq!(version(&db), 6);
    db.execute_batch("ALTER TABLE evidence_agents DROP COLUMN last_termination")
        .unwrap();
    let cursor = || f.run(&["agent", "cursor", "--project", "demo", "--agent", &id]);
    let before = cursor();
    assert_eq!(before["cursor"]["last_seq"], 8);
    assert_eq!(before["cursor"]["last_digest"], "0".repeat(64));
    assert_eq!(
        before["cursor"]["last_termination"],
        serde_json::Value::Null
    );
    assert_eq!(version(&db), 6);
    assert!(
        db.prepare("SELECT last_termination FROM evidence_agents")
            .is_err()
    );
    let mut store = Store::open(&path, &vault).unwrap();
    assert_eq!(version(&db), 7);
    assert_eq!(cursor(), before);
    assert!(
        db.execute(
            "UPDATE evidence_agents SET last_termination='evidence-full'",
            []
        )
        .is_err()
    );
    db.execute(
        "UPDATE evidence_agents SET last_termination='stale-binding'",
        [],
    )
    .unwrap();
    store.rebuild().unwrap();
    assert_eq!(cursor()["cursor"]["last_termination"], "stale-binding");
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
    restore_v4(&db);
    let vault = open_vault(&state).unwrap();
    let mut store = Store::open(&path, &vault).unwrap();
    assert_eq!(version(&db), 7);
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
    restore_v4(&db);
    std::fs::remove_file(f.dir().join("dsh/topic.md")).unwrap();
    let mut collector = Collector::open(&state, &vault).unwrap();
    assert_eq!(collector.capture(&root).unwrap().queued, 1);
    assert_eq!(version(&db), 4);
    assert_eq!(collector.drain().unwrap().items[0].action, "missing");
    assert_eq!(version(&db), 7);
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
    assert_eq!(version(&db), 7);
}

#[test]
fn v5_evidence_stays_unsigned_after_rollback_retry_and_rebuild() {
    let f = Fixture::new();
    f.register("dsh");
    f.replace("dsh/topic.md", b"orchard");
    f.run(&["scan"]);
    let state = f.dir().join("state");
    let path = state.join("memory.sqlite3");
    let db = Connection::open(&path).unwrap();
    restore_v4(&db);
    db.execute_batch(include_str!("../migrations/005_evidence.sql"))
        .unwrap();
    db.execute_batch(
        "PRAGMA user_version=5;
         INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,
                                   version,binding_position,kind)
         SELECT r.scope,lower(hex(zeroblob(32))),'dsh-headless',r.memory_id,b.source_id,
                r.version,b.position,'tool-read'
         FROM revisions r JOIN bindings b USING(memory_id);
         CREATE INDEX evidence_by_grant ON events(position);",
    )
    .unwrap();
    let vault = open_vault(&state).unwrap();
    // A collision on the last DDL statement must roll back ALTER TABLE too.
    assert!(Store::open(&path, &vault).is_err());
    assert_eq!(version(&db), 5);
    assert!(db.prepare("SELECT agent_id FROM load_evidence").is_err());
    assert!(db.prepare("SELECT * FROM evidence_agents").is_err());
    db.execute_batch("DROP INDEX evidence_by_grant").unwrap();
    let mut store = Store::open(&path, &vault).unwrap();
    assert_eq!(version(&db), 7);
    store.rebuild().unwrap();
    let rows: i64 = db
        .query_row(
            "SELECT count(*) FROM load_evidence WHERE agent_id IS NULL AND producer='dsh-headless'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn grant_scope_replay_cursor_and_revocation_survive_rebuild() {
    let f = Fixture::new();
    let path = f.dir().join("memory.sqlite3");
    let vault = open_vault(f.dir()).unwrap();
    let mut store = Store::open(&path, &vault).unwrap();
    let db = Connection::open(path).unwrap();
    let scope = "f".repeat(64);
    let agent = "a".repeat(32);
    let next = "b".repeat(32);
    let grant = |id: &str, key_bytes: i64| {
        db.execute(
            "INSERT INTO evidence_agents(scope,agent_id,root_id,public_key)
         VALUES (?1,?2,?3,zeroblob(?4))",
            rusqlite::params![scope, id, "c".repeat(64), key_bytes],
        )
    };
    assert!(grant("raw-agent", 32).is_err());
    assert!(grant(&agent, 31).is_err());
    grant(&agent, 32).unwrap();
    assert!(grant(&next, 32).is_err());
    let record = |project: &str, id: &str, session: &str| {
        db.execute(
            "INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,
            version,binding_position,kind,agent_id)
         VALUES (?1,?2,'external','memory','topic',1,1,'tool-read',?3)",
            [project, session, id],
        )
    };
    assert!(record(&"d".repeat(64), &agent, &"1".repeat(64)).is_err());
    record(&scope, &agent, &"1".repeat(64)).unwrap();
    assert!(
        db.execute("UPDATE evidence_agents SET last_seq=1", [])
            .is_err()
    );
    db.execute(
        "UPDATE evidence_agents SET last_seq=7,last_digest=zeroblob(32),revoked=1",
        [],
    )
    .unwrap();
    assert!(record(&scope, &agent, &"2".repeat(64)).is_err());
    grant(&next, 32).unwrap();
    record(&scope, &next, &"2".repeat(64)).unwrap();
    store.rebuild().unwrap();
    let cursor: (i64, i64) = db
        .query_row(
            "SELECT last_seq,revoked FROM evidence_agents WHERE agent_id=?1",
            [&agent],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(cursor, (7, 1));
}
