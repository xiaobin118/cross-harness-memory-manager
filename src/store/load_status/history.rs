//! Signed and unsigned observations never authorize a projection or advance a revision.
mod agents;
use super::{Endpoints, Kind, Observation, Store, read_input, wire};
use crate::{
    Error, Result,
    model::{Harness, project_scope},
    registry,
};
pub use agents::{Agent, SIGNED_LIMIT, SignedOutcome, read_agent_cursor};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, io::Read};

const KEEP_SECONDS: i64 = 30 * 24 * 60 * 60;
const PROJECT_LIMIT: usize = 4096;

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum Producer {
    External,
    DshHeadless,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionReport {
    schema_version: u32,
    #[serde(deserialize_with = "wire::label")]
    producer: Producer,
    session_id: String,
    #[serde(deserialize_with = "wire::observations")]
    observations: Vec<Observation>,
}

impl SessionReport {
    pub fn read(input: impl Read) -> Result<Self> {
        read_input(input)
    }

    fn check(&self) -> Result<()> {
        if self.schema_version != registry::SCHEMA_VERSION
            || self.session_id.trim().is_empty()
            || self.session_id.len() > 128
            || self.session_id.chars().any(char::is_control)
            || self.observations.is_empty()
        {
            return Err(Error::InvalidInput);
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct EvidenceReceipt {
    pub session_ref: String,
    pub inserted: usize,
    /// Signed submissions only. A session can span multiple sequence numbers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_digest: Option<String>,
}

#[derive(Serialize)]
pub struct EvidenceCapacity {
    pub active: usize,
    pub expired: usize,
    pub limit: usize,
    pub remaining: usize,
    pub oldest_expires_at: Option<i64>,
}

#[derive(Serialize)]
pub struct StoredEvidence {
    pub agent_id: Option<String>,
    pub session_ref: String,
    pub producer: String,
    #[serde(flatten)]
    pub(super) observation: Observation,
    pub recorded_at: i64,
    pub current: bool,
}

fn validate_ref(value: &str) -> Result<()> {
    if value.len() != 64 || !value.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
        return Err(Error::InvalidInput);
    }
    Ok(())
}

fn clock(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT unixepoch()", [], |r| r.get(0))?)
}

pub(super) fn history(
    db: &Connection,
    scope: &str,
    session: Option<&str>,
    endpoints: &Endpoints,
) -> Result<Vec<StoredEvidence>> {
    let mut stmt = db.prepare(
        "SELECT e.session_ref,e.producer,e.memory_id,e.source_id,e.version,e.binding_position,e.kind,e.recorded_at,
                e.agent_id,a.root_id
         FROM load_evidence e LEFT JOIN evidence_agents a
           ON e.scope=a.scope AND e.agent_id=a.agent_id AND a.revoked=0
         WHERE e.scope=?1 AND e.recorded_at>?2
         AND (?3 IS NULL OR e.session_ref=?3) ORDER BY e.recorded_at DESC,e.rowid DESC",
    )?;
    let mut rows = stmt.query(params![scope, clock(db)? - KEEP_SECONDS, session])?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        let observation = Observation {
            memory_id: row.get(2)?,
            source_id: row.get(3)?,
            version: row.get(4)?,
            binding_position: row.get(5)?,
            kind: match row.get::<_, String>(6)?.as_str() {
                "session-loaded" => Kind::SessionLoaded,
                "tool-read" => Kind::ToolRead,
                _ => return Err(Error::DatabaseIncompatible),
            },
        };
        let agent_id: Option<String> = row.get(8)?;
        let authorized_root: Option<String> = row.get(9)?;
        let current = endpoints
            .matching(&observation)
            .is_some_and(|i| match &agent_id {
                None => !endpoints.items[i].feedback_requires_signature,
                Some(_) => authorized_root.as_ref() == Some(&endpoints.items[i].root_id),
            });
        items.push(StoredEvidence {
            agent_id,
            session_ref: row.get(0)?,
            producer: row.get(1)?,
            recorded_at: row.get(7)?,
            current,
            observation,
        });
    }
    Ok(items)
}

pub(super) fn aggregate(
    db: &Connection,
    scope: &str,
    endpoints: &mut Endpoints,
    authenticated_only: bool,
) -> Result<()> {
    let mut seen = HashSet::new();
    for row in history(db, scope, None, endpoints)? {
        if row.current && (!authenticated_only || row.agent_id.is_some()) {
            let i = endpoints.positions[&row.observation.source_id];
            let item = &mut endpoints.items[i];
            item.apply(row.observation.kind);
            if seen.insert((i, row.session_ref)) {
                item.recorded_sessions += 1;
                item.authenticated_sessions += usize::from(row.agent_id.is_some());
            }
        }
    }
    Ok(())
}

impl SessionReport {
    fn ids(&self) -> HashSet<&str> {
        self.observations
            .iter()
            .map(|o| o.memory_id.as_str())
            .collect()
    }

    fn producer_name(&self) -> &'static str {
        match self.producer {
            Producer::External => "external",
            Producer::DshHeadless => "dsh-headless",
        }
    }

    fn reference(&self, scope: &str, agent: Option<&str>) -> Result<String> {
        let producer = self.producer_name();
        let bytes = match agent {
            None => serde_json::to_vec(&("chm-session-v1", scope, producer, &self.session_id))?,
            Some(id) => serde_json::to_vec(&(
                "chm-agent-session-v1",
                scope,
                id,
                producer,
                &self.session_id,
            ))?,
        };
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    fn persist(
        &self,
        tx: &Connection,
        scope: &str,
        endpoints: &Endpoints,
        agent: Option<&Agent>,
    ) -> Result<EvidenceReceipt> {
        let agent_id = agent.map(|a| a.agent_id.as_str());
        let session_ref = self.reference(scope, agent_id)?;
        let producer = self.producer_name();
        let now = clock(tx)?;
        tx.execute(
            "DELETE FROM load_evidence WHERE scope=?1 AND recorded_at<=?2",
            params![scope, now - KEEP_SECONDS],
        )?;
        let mut inserted = 0;
        let mut write = tx.prepare(
                    "INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,version,
                      binding_position,kind,recorded_at,agent_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                      ON CONFLICT DO NOTHING",
                )?;
        for event in &self.observations {
            let i = match agent {
                Some(_) => endpoints.matching(event),
                None => endpoints.matching_unsigned(event),
            }
            .ok_or(Error::InvalidInput)?;
            if agent.is_some_and(|a| a.root_id != endpoints.items[i].root_id) {
                return Err(Error::ScopeMismatch);
            }
            if matches!(self.producer, Producer::DshHeadless)
                && endpoints.items[i].harness != Harness::Dsh
            {
                return Err(Error::ScopeMismatch);
            }
            let kind = match event.kind {
                Kind::SessionLoaded => "session-loaded",
                Kind::ToolRead => "tool-read",
            };
            inserted += write.execute(params![
                scope,
                session_ref,
                producer,
                event.memory_id,
                event.source_id,
                event.version,
                event.binding_position,
                kind,
                now,
                agent_id
            ])?;
        }
        let total: usize = tx.query_row(
            "SELECT count(*) FROM load_evidence WHERE scope=?1",
            [scope],
            |r| r.get(0),
        )?;
        if total > PROJECT_LIMIT {
            return Err(Error::EvidenceFull);
        }
        Ok(EvidenceReceipt {
            session_ref,
            inserted,
            payload_digest: None,
        })
    }
}

impl<K> Store<'_, K> {
    pub fn record_evidence(&self, project: &str, report: SessionReport) -> Result<EvidenceReceipt> {
        report.check()?;
        self.with_endpoints(
            project,
            TransactionBehavior::Immediate,
            Some(&report.ids()),
            |tx, scope, endpoints| report.persist(tx, scope, &endpoints, None),
        )
    }

    pub fn evidence(&self, project: &str, session: Option<&str>) -> Result<Vec<StoredEvidence>> {
        if let Some(value) = session {
            validate_ref(value)?;
        }
        self.with_endpoints(
            project,
            TransactionBehavior::Deferred,
            None,
            |tx, scope, endpoints| history(tx, scope, session, &endpoints),
        )
    }

    /// Count retained observations without requiring current endpoints or ingress.
    /// Stale and revoked observations still occupy slots until they expire.
    pub fn evidence_capacity(&self, project: &str) -> Result<EvidenceCapacity> {
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        Ok(self.db.query_row(
            "WITH retained AS (
                SELECT recorded_at, recorded_at > unixepoch()-?2 AS active
                FROM load_evidence WHERE scope=?1
             )
             SELECT count(*) FILTER (WHERE active), count(*) FILTER (WHERE NOT active),
                    min(recorded_at) FILTER (WHERE active) + ?2
             FROM retained",
            params![project_scope(project), KEEP_SECONDS],
            |row| {
                let active = row.get(0)?;
                Ok(EvidenceCapacity {
                    active,
                    expired: row.get(1)?,
                    limit: PROJECT_LIMIT,
                    remaining: PROJECT_LIMIT.saturating_sub(active),
                    oldest_expires_at: row.get(2)?,
                })
            },
        )?)
    }

    // Deletion must work even when roots or ingress are no longer accessible.
    pub fn forget_evidence(&self, project: &str, session: &str) -> Result<usize> {
        validate_ref(session)?;
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        Ok(self.db.execute(
            "DELETE FROM load_evidence WHERE scope=?1 AND session_ref=?2",
            params![project_scope(project), session],
        )?)
    }

    pub fn purge_expired_evidence(&self, project: &str) -> Result<usize> {
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        Ok(self.db.execute(
            "DELETE FROM load_evidence WHERE scope=?1 AND recorded_at<=unixepoch()-?2",
            params![project_scope(project), KEEP_SECONDS],
        )?)
    }
}
