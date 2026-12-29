//! Capture status is local to a registered root. Neither the timestamp nor a
//! drained outbox proves that the current bytes on disk still match a scan.
use super::{lock, registry};
use crate::{Error, Result};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{collections::HashMap, path::Path};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CaptureHealth {
    pub scanned: bool,
    pub last_success_at: Option<i64>,
    pub dirty: bool,
    pub gap: bool,
    pub pending: u64,
}

impl CaptureHealth {
    pub fn clean(&self) -> bool {
        self.scanned && !self.dirty && !self.gap && self.pending == 0
    }
}

#[derive(Debug, Serialize)]
pub struct RootStatus {
    pub root_id: String,
    #[serde(flatten)]
    pub capture: CaptureHealth,
}

pub fn root_status(state: &Path, project: &str) -> Result<Vec<RootStatus>> {
    if project.trim().is_empty() {
        return Err(Error::InvalidInput);
    }
    if !state.try_exists()? {
        return Ok(Vec::new());
    }
    let state = dunce::canonicalize(state)?;
    let _registry = registry::read_lock(&state)?;
    let roots = registry::list(&state)?.roots;
    if roots.iter().any(|r| state.starts_with(r.path())) {
        return Err(Error::InvalidInput);
    }
    let _guard = lock(&state)?;
    let mut health = read_health(&state)?;
    Ok(roots
        .iter()
        .filter(|r| r.project() == project)
        .map(|r| RootStatus {
            root_id: r.id().to_owned(),
            capture: health.remove(r.id()).unwrap_or_default(),
        })
        .collect())
}

/// Caller holds the collector lock. No central database or vault required.
pub(crate) fn read_health(state: &Path) -> Result<HashMap<String, CaptureHealth>> {
    let path = state.join("ingress.sqlite3");
    if !path.try_exists()? {
        return Ok(HashMap::new());
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = conn.unchecked_transaction()?;
    stream_health(&tx)
}

/// Share the inventory transaction when validating a derived publication.
pub(crate) fn stream_health(
    tx: &rusqlite::Transaction<'_>,
) -> Result<HashMap<String, CaptureHealth>> {
    if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 1 {
        return Err(Error::DatabaseIncompatible);
    }
    // Older v1 files have no capture clock. In particular, don't substitute
    // max(outbox.observed_at), which omits successful no-change scans.
    let clock = if tx.table_exists(None, "capture_times")? {
        "(SELECT last_success_at FROM capture_times WHERE root_id=s.root_id)"
    } else {
        "NULL"
    };
    let mut stmt = tx.prepare(&format!(
        "WITH pending AS (SELECT root_id, count(*) AS n FROM outbox WHERE acknowledged=0 GROUP BY root_id)
         SELECT s.root_id,s.scanned,s.dirty,s.gap,coalesce(p.n,0),{clock}
         FROM streams s LEFT JOIN pending p USING(root_id)"
    ))?;
    Ok(stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                CaptureHealth {
                    scanned: r.get(1)?,
                    dirty: r.get(2)?,
                    gap: r.get(3)?,
                    pending: r.get(4)?,
                    last_success_at: r.get(5)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?)
}
