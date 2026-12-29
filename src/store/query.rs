use super::Store;
use crate::{Error, Result, model::project_scope};
use rusqlite::{Row, params};
use serde::Serialize;

/// Metadata only. A locked vault need not be opened to display this view.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MemorySummary {
    pub memory_id: String,
    pub version: u64,
    pub scope: String,
    pub indexed: bool,
}

fn read_summary(row: &Row<'_>) -> rusqlite::Result<MemorySummary> {
    Ok(MemorySummary {
        memory_id: row.get(0)?,
        version: row.get(1)?,
        scope: row.get(2)?,
        indexed: row.get(3)?,
    })
}

impl<K> Store<'_, K> {
    pub fn memories(&self, project: Option<&str>) -> Result<Vec<MemorySummary>> {
        self.summaries(project.map(project_scope), None)
    }

    pub fn summary(&self, memory_id: &str) -> Result<MemorySummary> {
        self.summaries(None, Some(memory_id))?
            .pop()
            .ok_or(Error::Missing)
    }

    /// Resolve each literal phrase hit and its version in a single read snapshot.
    pub fn search_summaries(&self, project: &str, query: &str) -> Result<Vec<MemorySummary>> {
        if query.trim().is_empty() || query.contains('\0') {
            return Err(Error::InvalidInput);
        }
        let phrase = format!("\"{}\"", query.replace('"', "\"\""));
        let mut statement = self.db.prepare(
            "SELECT r.memory_id, r.version, r.scope, 1
             FROM memory_fts f
             JOIN revisions r ON r.memory_id = f.memory_id AND r.scope = f.scope
              AND r.version = (SELECT MAX(version) FROM revisions WHERE memory_id = f.memory_id)
             WHERE f.scope = ?1 AND memory_fts MATCH ?2
             ORDER BY f.rank, r.memory_id",
        )?;
        let rows = statement.query_map(params![project_scope(project), phrase], read_summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn summaries(&self, scope: Option<String>, memory: Option<&str>) -> Result<Vec<MemorySummary>> {
        // Read the heads and FTS membership from the same SQLite snapshot.
        // The uncorrelated IN collects the unindexed FTS columns once per list.
        let mut statement = self.db.prepare(
            "SELECT memory_id, MAX(version), scope,
                    (memory_id, scope) IN (SELECT memory_id, scope FROM memory_fts)
             FROM revisions
             WHERE (?1 IS NULL OR scope = ?1) AND (?2 IS NULL OR memory_id = ?2)
             GROUP BY memory_id, scope ORDER BY memory_id",
        )?;
        let rows = statement.query_map(params![scope, memory], read_summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
