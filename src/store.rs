//! Append-only central log and transactional, rebuildable read models.
pub mod activity;
mod audit;
mod context;
mod diagnose;
mod event;
pub mod extract;
mod load_status;
mod materialize;
mod query;
mod sidebar;
pub use sidebar::empty_projects;
pub(crate) mod recall;
pub use audit::AuditEvent;
pub use context::{ContextItem, ContextPack, ContextPolicy, ContextWarning};
pub use diagnose::Diagnosis;
pub use load_status::{
    Agent, Curation, EvidenceCapacity, EvidenceReceipt, Lineage, LineageInput, LoadEvidence,
    LoadStatus, SIGNED_LIMIT, SessionReport, SignedOutcome, StoredEvidence, read_agent_cursor,
};
pub use query::MemorySummary;
pub use recall::CatalogEntry;
// Preserve the original library entry points for existing clients.
pub use crate::application::recall::{RecallRequest, recall, recall_request};

pub use event::{Decision, DecisionBatch, Receipt, Revision};

use crate::{Error, Result, keys::KeyProvider, vault::Vault};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use std::{path::Path, time::Duration};

pub struct Store<'a, K> {
    pub(crate) db: Connection,
    pub(crate) vault: &'a Vault<K>,
}

const SCHEMA: &str = include_str!("../migrations/001_core.sql");
const DATABASE_VERSION: i64 = 7;

impl<'a, K: KeyProvider> Store<'a, K> {
    pub fn open(path: &Path, vault: &'a Vault<K>) -> Result<Self> {
        Self::open_with_timeout(path, vault, Duration::from_secs(5))
    }

    pub(crate) fn open_with_timeout(
        path: &Path,
        vault: &'a Vault<K>,
        timeout: Duration,
    ) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.busy_timeout(timeout)?;
        let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::DatabaseIncompatible);
        }
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;",
        )?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?;
        if !(0..=DATABASE_VERSION).contains(&version) {
            return Err(Error::DatabaseIncompatible);
        }
        if version == 0 {
            tx.execute_batch(SCHEMA)?;
        }
        // Check the actual virtual table even when opening an existing database.
        tx.prepare("SELECT rowid FROM memory_fts WHERE memory_fts MATCH ?1 LIMIT 1")
            .map_err(|_| Error::DatabaseIncompatible)?;
        if version < 2 {
            tx.execute_batch(include_str!("../migrations/002_observations.sql"))?;
        }
        if version < 3 {
            tx.execute_batch(include_str!("../migrations/003_review.sql"))?;
        }
        if version < 4 {
            tx.execute_batch(include_str!("../migrations/004_projection.sql"))?;
        }
        if version < 5 {
            tx.execute_batch(include_str!("../migrations/005_evidence.sql"))?;
        }
        if version < 6 {
            tx.execute_batch(include_str!("../migrations/006_agents.sql"))?;
        }
        if version < 7 {
            tx.execute_batch(include_str!("../migrations/007_feedback.sql"))?;
            tx.pragma_update(None, "user_version", DATABASE_VERSION)?;
        }
        // Also cover existing v6 stores. This optional lookup index adds
        // no new data fields or compatibility requirements for readers.
        tx.execute_batch("CREATE INDEX IF NOT EXISTS bindings_by_memory ON bindings(memory_id);")?;
        tx.commit()?;
        Ok(Self { db, vault })
    }

    /// None expects a new memory. Re-delivery is checked before the version
    /// guard, so a lost acknowledgement can be recovered even after later edits.
    pub fn commit(&mut self, expected: Option<u64>, batch: DecisionBatch) -> Result<Receipt> {
        // These decisions must be constructed by the corresponding service,
        // never accepted directly from a deserialized event.
        if batch.decisions.iter().any(|d| {
            matches!(
                d,
                Decision::Resolve(_)
                    | Decision::Ingress(_)
                    | Decision::Projection(_)
                    | Decision::Track(_)
                    | Decision::MergePlanned(_)
                    | Decision::MergeApplied(_)
            )
        }) {
            return Err(Error::InvalidInput);
        }
        self.commit_internal(expected, batch)
    }

    pub(crate) fn commit_internal(
        &mut self,
        expected: Option<u64>,
        batch: DecisionBatch,
    ) -> Result<Receipt> {
        batch.validate()?;
        if let Some(receipt) = duplicate(&self.db, &batch)? {
            return Ok(receipt);
        }
        let index_text = batch.prepare(self.vault)?;
        let payload = serde_json::to_string(&batch.decisions)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another connection may have committed while we resolved the vault.
        if let Some(receipt) = duplicate(&tx, &batch)? {
            return Ok(receipt);
        }
        let current = current_version(&tx, &batch)?;
        // A prepared operation is a durable fence across process failure.
        // Other memories remain writable while this one awaits readback.
        let pending: Option<String> = tx
            .query_row(
                "SELECT p.plan_id FROM operations o JOIN plans p USING(plan_id)
             WHERE p.memory_id=?1 AND o.status='prepared'",
                [&batch.memory_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = pending
            && !matches!(batch.decisions.as_slice(),
            [Decision::Projection(step)] if step.finishes(&id))
        {
            return Err(Error::Unstable);
        }
        if batch
            .decisions
            .iter()
            .any(|d| matches!(d, Decision::ConfirmProjection { .. }))
            && (batch
                .decisions
                .iter()
                .any(|d| matches!(d, Decision::OpenConflict { .. }))
                || tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM conflicts WHERE memory_id=?1 AND status='open')",
                    [&batch.memory_id],
                    |row| row.get::<_, bool>(0),
                )?)
        {
            return Err(Error::StaleVersion);
        }
        if expected != current {
            return Err(Error::StaleVersion);
        }
        let version = batch.next_version(current)?;
        let (collector, seq) = batch.stream.as_ref().map(|(id, n)| (id, *n)).unzip();
        let position = tx.query_row(
            "INSERT INTO events(event_id,memory_id,scope,version,correlation_id,causation_id,
                                collector_id,source_seq,payload,index_text)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) RETURNING position",
            params![
                batch.event_id,
                batch.memory_id,
                batch.scope,
                version,
                batch.correlation_id,
                batch.causation_id,
                collector,
                seq,
                payload,
                index_text
            ],
            |r| r.get(0),
        )?;
        let receipt = Receipt { position, version };
        materialize::apply(&tx, &batch, &receipt, index_text.as_deref())?;
        crate::collector::protect_sources(&tx, &batch.memory_id)?;
        tx.commit()?;
        Ok(receipt)
    }

    pub fn head(&self, memory_id: &str) -> Result<Option<Revision>> {
        let row: Option<(u64, String)> = self
            .db
            .query_row(
                "SELECT version, body FROM revisions WHERE memory_id=?1
                 ORDER BY version DESC LIMIT 1",
                [memory_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(version, body)| {
            Ok(Revision {
                version,
                body: serde_json::from_str(&body)?,
            })
        })
        .transpose()
    }

    pub fn cursor(&self, collector: &str) -> Result<u64> {
        confirmed(&self.db, collector)
    }

    pub fn open_conflicts(&self, memory_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.db.prepare(
            "SELECT conflict_id FROM conflicts WHERE memory_id=?1 AND status='open'
             ORDER BY position,conflict_id",
        )?;
        let rows = stmt.query_map([memory_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A literal FTS phrase, never a caller-provided MATCH expression.
    pub fn search(&self, project: &str, query: &str) -> Result<Vec<String>> {
        Ok(self
            .search_summaries(project, query)?
            .into_iter()
            .map(|m| m.memory_id)
            .collect())
    }

    /// Rebuild only SQLite views. No filesystem reads, key lookups, watcher
    /// callbacks or projection writes can occur via the shared reducer.
    pub fn rebuild(&mut self) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "DELETE FROM projection_intents; DELETE FROM merge_plans;
             DELETE FROM operations; DELETE FROM plans; DELETE FROM bindings;
                          DELETE FROM conflicts; DELETE FROM revisions; DELETE FROM memory_fts;
                          DELETE FROM consumer_cursors;",
        )?;
        {
            let mut stmt = tx.prepare("SELECT * FROM events ORDER BY position")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let (batch, receipt) = decode(row)?;
                if batch.next_version(current_version(&tx, &batch)?)? != receipt.version {
                    return Err(Error::StaleVersion);
                }
                let text: Option<String> = row.get("index_text")?;
                materialize::apply(&tx, &batch, &receipt, text.as_deref())?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn confirmed(db: &Connection, collector: &str) -> Result<u64> {
    Ok(db
        .query_row(
            "SELECT seq FROM consumer_cursors WHERE collector_id=?1",
            [collector],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

fn current_version(db: &Connection, batch: &DecisionBatch) -> Result<Option<u64>> {
    if let Some((collector, n)) = &batch.stream
        && *n != confirmed(db, collector)? + 1
    {
        return Err(Error::SequenceGap);
    }
    let head: Option<(u64, String)> = db
        .query_row(
            "SELECT version,scope FROM revisions WHERE memory_id=?1 ORDER BY version DESC LIMIT 1",
            [&batch.memory_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match head {
        Some((_, scope)) if scope != batch.scope => Err(Error::ScopeMismatch),
        Some((version, _)) => Ok(Some(version)),
        None => Ok(None),
    }
}

fn duplicate(db: &Connection, batch: &DecisionBatch) -> Result<Option<Receipt>> {
    let mut stmt = db.prepare("SELECT * FROM events WHERE event_id=?1")?;
    let mut rows = stmt.query([&batch.event_id])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let (stored, receipt) = decode(row)?;
    if &stored != batch {
        return Err(Error::EventIdConflict);
    }
    Ok(Some(receipt))
}

fn decode(row: &Row<'_>) -> Result<(DecisionBatch, Receipt)> {
    if row.get::<_, i64>("schema_version")? != 1 {
        return Err(Error::DatabaseIncompatible);
    }
    let collector: Option<String> = row.get("collector_id")?;
    let payload: String = row.get("payload")?;
    let batch = DecisionBatch {
        event_id: row.get("event_id")?,
        memory_id: row.get("memory_id")?,
        scope: row.get("scope")?,
        correlation_id: row.get("correlation_id")?,
        causation_id: row.get("causation_id")?,
        stream: collector.zip(row.get("source_seq")?),
        decisions: serde_json::from_str(&payload)?,
    };
    Ok((
        batch,
        Receipt {
            position: row.get("position")?,
            version: row.get("version")?,
        },
    ))
}
