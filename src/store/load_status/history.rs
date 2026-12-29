//! Caller-reported observations. These rows are deliberately removable and
//! never confer trust, advance a revision, or authorize a projection.
use super::{Endpoints, Kind, Observation, Store, read_input};
use crate::{
    Error, Result,
    model::{Harness, project_scope},
    registry,
};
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
    producer: Producer,
    session_id: String,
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
}

#[derive(Serialize)]
pub struct StoredEvidence {
    pub session_ref: String,
    pub producer: String,
    #[serde(flatten)]
    observation: Observation,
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

fn history(
    db: &Connection,
    scope: &str,
    session: Option<&str>,
    endpoints: &Endpoints,
) -> Result<Vec<StoredEvidence>> {
    let mut stmt = db.prepare(
        "SELECT session_ref,producer,memory_id,source_id,version,binding_position,kind,recorded_at
         FROM load_evidence WHERE scope=?1 AND recorded_at>?2
         AND (?3 IS NULL OR session_ref=?3) ORDER BY recorded_at DESC,rowid DESC",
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
        items.push(StoredEvidence {
            session_ref: row.get(0)?,
            producer: row.get(1)?,
            recorded_at: row.get(7)?,
            current: endpoints.matching(&observation).is_some(),
            observation,
        });
    }
    Ok(items)
}

pub(super) fn aggregate(db: &Connection, scope: &str, endpoints: &mut Endpoints) -> Result<()> {
    let mut seen = HashSet::new();
    for row in history(db, scope, None, endpoints)? {
        if let Some(i) = endpoints.matching(&row.observation) {
            let item = &mut endpoints.items[i];
            item.apply(row.observation.kind);
            if seen.insert((i, row.session_ref)) {
                item.recorded_sessions += 1;
            }
        }
    }
    Ok(())
}

impl<K> Store<'_, K> {
    pub fn record_evidence(&self, project: &str, report: SessionReport) -> Result<EvidenceReceipt> {
        report.check()?;
        self.with_endpoints(
            project,
            TransactionBehavior::Immediate,
            |tx, scope, endpoints| {
                let producer = match report.producer {
                    Producer::External => "external",
                    Producer::DshHeadless => "dsh-headless",
                };
                // A scoped pseudonym, not a secret or an authentication mechanism.
                let session_ref = format!(
                    "{:x}",
                    Sha256::digest(serde_json::to_vec(&(
                        "chm-session-v1",
                        scope,
                        producer,
                        &report.session_id
                    ))?)
                );
                let now = clock(tx)?;
                tx.execute(
                    "DELETE FROM load_evidence WHERE scope=?1 AND recorded_at<=?2",
                    params![scope, now - KEEP_SECONDS],
                )?;
                let mut inserted = 0;
                let mut write=tx.prepare(
                "INSERT INTO load_evidence(scope,session_ref,producer,memory_id,source_id,version,
                  binding_position,kind,recorded_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
                  ON CONFLICT DO NOTHING")?;
                for event in report.observations {
                    let i = endpoints.matching(&event).ok_or(Error::InvalidInput)?;
                    if matches!(report.producer, Producer::DshHeadless)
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
                        now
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
                })
            },
        )
    }

    pub fn evidence(&self, project: &str, session: Option<&str>) -> Result<Vec<StoredEvidence>> {
        if let Some(value) = session {
            validate_ref(value)?;
        }
        self.with_endpoints(
            project,
            TransactionBehavior::Deferred,
            |tx, scope, endpoints| history(tx, scope, session, &endpoints),
        )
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
