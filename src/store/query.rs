use super::{Store, diagnose};
use crate::{Error, Result, model::project_scope};
use rusqlite::{Row, params};
use serde::Serialize;

pub(super) enum SearchMode {
    Interactive,
    RecallPhrase,
    RecallTerms,
}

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

fn is_han(c: char) -> bool {
    // Unified ideographs, their extensions, and compatibility ideographs.
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' |
        '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{2ee5f}' |
        '\u{2f800}'..='\u{2fa1f}' | '\u{30000}'..='\u{3347f}')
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
        // A new hard link can revoke eligibility before a sealed revision
        // reaches the central DB. Do not disclose a hit on the old FTS row.
        let _guard = if self
            .db
            .path()
            .is_some_and(|p| std::path::Path::new(p).ends_with("memory.sqlite3"))
        {
            Some(crate::collector::lock(diagnose::state(&self.db)?)?)
        } else {
            None
        };
        self.search_locked(project, query, None, -1, SearchMode::Interactive)
    }

    pub(super) fn search_locked(
        &self,
        project: &str,
        query: &str,
        allowed: Option<&[(&str, u64, u8)]>,
        limit: i64,
        mode: SearchMode,
    ) -> Result<Vec<MemorySummary>> {
        let restricted = diagnose::restricted_sources(&self.db)?;
        let task_terms = matches!(mode, SearchMode::RecallTerms);
        let phrase = if task_terms {
            let words: Vec<_> = query
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| word.chars().count() >= 4)
                .filter(|word| {
                    !matches!(
                        word.to_ascii_lowercase().as_str(),
                        "what"
                            | "which"
                            | "with"
                            | "from"
                            | "that"
                            | "this"
                            | "please"
                            | "should"
                            | "does"
                            | "have"
                            | "could"
                            | "would"
                            | "your"
                            | "about"
                    )
                })
                .take(12)
                .map(|word| format!("\"{word}\""))
                .collect();
            if words.is_empty() {
                return Ok(Vec::new());
            }
            words.join(" OR ")
        } else {
            format!("\"{}\"", query.replace('"', "\"\""))
        };
        // unicode61 can tokenize a whole Han sentence as one word. Supplement
        // ranked phrase matches with exact substrings of the same scoped FTS
        // rows. For punctuation-bearing Han queries, a token-only match would
        // silently discard e.g. percent signs, underscores and quotes.
        let literal = (!task_terms && query.chars().any(is_han)).then_some(query);
        let exact = literal.is_some()
            && query
                .chars()
                .any(|c| !c.is_alphanumeric() && !c.is_whitespace());
        // FTS5's default rank uses statistics from every project, even when
        // the WHERE clause excludes unapproved revisions. For recall, each
        // highlighted span adds two bytes to this row alone. Normalize by
        // size with a 256-byte offset so very short notes don't dominate.
        // Interactive search retains its original FTS5 ranking.
        let mut statement = self.db.prepare(
            "WITH ranked AS MATERIALIZED (
                SELECT f.memory_id, CASE WHEN ?8 THEN
                    (octet_length(f.body) - octet_length(highlight(memory_fts, 2, '[', ']')))
                    / (256.0 + octet_length(f.body))
                ELSE f.rank END AS score FROM memory_fts f
                WHERE f.scope = ?1 AND memory_fts MATCH ?2
                  AND (NOT ?4 OR instr(f.body, ?3) > 0)
             ), hits AS (
                SELECT memory_id, score, 0 AS tier FROM ranked
                UNION ALL
                SELECT f.memory_id, NULL, 1 FROM memory_fts f
                WHERE ?3 IS NOT NULL AND f.scope = ?1 AND instr(f.body, ?3) > 0
                  AND f.memory_id NOT IN (SELECT memory_id FROM ranked)
             ), eligible AS MATERIALIZED (
                SELECT json_extract(value,'$[0]') AS id, json_extract(value,'$[1]') AS version,
                       json_extract(value,'$[2]') AS importance FROM json_each(?6)
             )
             SELECT r.memory_id, r.version, r.scope, 1
             FROM hits h JOIN revisions r ON r.memory_id = h.memory_id AND r.scope = ?1
              AND r.version = (SELECT MAX(version) FROM revisions WHERE memory_id = h.memory_id)
             LEFT JOIN eligible e ON e.id=r.memory_id AND e.version=r.version
             WHERE r.memory_id NOT IN (
               SELECT memory_id FROM bindings WHERE source_id IN (SELECT value FROM json_each(?5))
             )
             AND (?6 IS NULL OR e.id IS NOT NULL)
             ORDER BY h.tier, h.score * (1.0 + COALESCE(e.importance,0)/400.0),
                      e.importance DESC, r.memory_id LIMIT ?7",
        )?;
        let rows = statement.query_map(
            params![
                project_scope(project),
                phrase,
                literal,
                exact,
                serde_json::to_string(&restricted)?,
                allowed.map(serde_json::to_string).transpose()?,
                limit,
                !matches!(mode, SearchMode::Interactive)
            ],
            read_summary,
        )?;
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
