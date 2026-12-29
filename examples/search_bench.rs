//! Query-only comparison with the pre-M2 phrase SQL. Synthetic, disposable DB.
//! cargo +stable run --locked --release --example search_bench
use chm::{
    keys::SystemKeys,
    store::{MemorySummary, Store},
    vault::Vault,
};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::time::Instant;

fn scope() -> String {
    format!("{:x}", Sha256::digest(b"chm-project-v1\0demo"))
}

fn phrase_only(db: &Connection, query: &str) -> Vec<MemorySummary> {
    let mut statement = db
        .prepare(
            "SELECT r.memory_id, r.version, r.scope, 1
         FROM memory_fts f
         JOIN revisions r ON r.memory_id = f.memory_id AND r.scope = f.scope
          AND r.version = (SELECT MAX(version) FROM revisions WHERE memory_id = f.memory_id)
         WHERE f.scope = ?1 AND memory_fts MATCH ?2
         ORDER BY f.rank, r.memory_id",
        )
        .unwrap();
    statement
        .query_map(
            params![scope(), format!("\"{}\"", query.replace('"', "\"\""))],
            |r| {
                Ok(MemorySummary {
                    memory_id: r.get(0)?,
                    version: r.get(1)?,
                    scope: r.get(2)?,
                    indexed: r.get(3)?,
                })
            },
        )
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn allocated(db: &Connection) -> i64 {
    db.query_row("SELECT (page_count-freelist_count)*page_size FROM pragma_page_count, pragma_freelist_count, pragma_page_size",[],|r|r.get(0)).unwrap()
}

fn main() {
    println!("SQLite {}", rusqlite::version());
    for n in [1000, 10000] {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::unconfigured(dir.path().join("vault"), SystemKeys);
        let path = dir.path().join("bench.sqlite");
        let store = Store::open(&path, &vault).unwrap();
        let db = Connection::open(&path).unwrap();
        // Populate the read models directly. No event replay, snapshot or key access.
        db.execute(
            "WITH RECURSIVE ids(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM ids WHERE i<?1)
            INSERT INTO events(event_id,memory_id,scope,version,correlation_id,payload,index_text)
            SELECT i,printf('%032x',i),CASE WHEN i%10=0 THEN 'other' ELSE ?2 END,1,i,'[{}]',
            CASE i%10 WHEN 0 THEN '缓存 缓存 cache cache cache'
              WHEN 1 THEN '在发布前检查构建缓存是否过期 check the cache'
              WHEN 2 THEN '缓存 warmup' ELSE '编译前先检查依赖 build dependencies' END
            FROM ids",
            params![n, scope()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO revisions SELECT memory_id,version,scope,'{}',position FROM events",
            [],
        )
        .unwrap();
        let initial = allocated(&db);
        db.execute(
            "INSERT INTO memory_fts SELECT memory_id,scope,index_text FROM events",
            [],
        )
        .unwrap();
        println!(
            "rows={n} incremental_fts_bytes={}",
            allocated(&db) - initial
        );
        for (query, expected) in [
            ("缓存", [n / 10, n / 5]),
            ("构建缓存", [0, n / 10]),
            ("cache", [n / 10, n / 10]),
            ("无结果", [0, 0]),
        ] {
            let mut times = [Vec::new(), Vec::new()];
            for trial in 0..55 {
                for i in [trial % 2, 1 - trial % 2] {
                    let now = Instant::now();
                    let result = if i == 0 {
                        phrase_only(&db, query)
                    } else {
                        store.search_summaries("demo", query).unwrap()
                    };
                    let micros = now.elapsed().as_micros();
                    assert_eq!(result.len(), expected[i]);
                    if trial >= 5 {
                        times[i].push(micros);
                    }
                }
            }
            for (i, mut samples) in times.into_iter().enumerate() {
                samples.sort_unstable();
                println!(
                    "{query} {} hits={} p50_us={} p95_us={}",
                    ["old", "new"][i],
                    expected[i],
                    samples[24],
                    samples[47]
                );
            }
        }
    }
}
