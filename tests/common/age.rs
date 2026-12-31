// Age a synthetic database without touching the system clock or waiting days.
pub fn revisions(state: &std::path::Path, days: u32) {
    let db = rusqlite::Connection::open(state.join("memory.sqlite3")).unwrap();
    let tx = db.unchecked_transaction().unwrap();
    let trigger: String = tx
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name='events_no_update'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    tx.execute_batch("DROP TRIGGER events_no_update").unwrap();
    tx.execute("UPDATE events SET observed_at=unixepoch()-?1*86400", [days])
        .unwrap();
    tx.execute_batch(&trigger).unwrap();
    tx.commit().unwrap();
}
