//! Local root grants. The signer owns its key. CHM stores only the public key.
//! Each grant has its own durable sequence, independent of collector offsets.
use super::{Endpoints, EvidenceReceipt, Producer, SessionReport, Store, wire};
use crate::{Error, Result, model::project_scope, reconcile::new_id, registry};
use crate::{model::Harness, store::Decision};
use ed25519_dalek::{Signature, VerifyingKey};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const SIGNED_LIMIT: usize = 128 * 1024;
const DOMAIN: &[u8] = b"chm-evidence-v1\n";

#[derive(Serialize)]
pub struct Agent {
    pub agent_id: String,
    pub root_id: String,
    pub last_seq: i64,
    pub revoked: bool,
}

/// A termination never has a receipt, session reference or insert count. Even
/// a sender predating termination cannot parse it as a successful observation.
#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SignedOutcome {
    Receipt(EvidenceReceipt),
    Termination {
        agent_id: String,
        sequence: i64,
        payload_digest: String,
        reason: String,
    },
}

#[derive(Serialize)]
struct Cursor {
    #[serde(flatten)]
    agent: Agent,
    scope: String,
    key_fingerprint: String,
    last_digest: Option<String>,
    last_termination: Option<String>,
}

/// Recovery must work before opening (and potentially upgrading) the store.
/// One SQLite read transaction covers both schema and replay cursor.
pub fn read_agent_cursor(path: &Path, project: &str, id: &str) -> Result<impl Serialize> {
    let scope = scope(project)?;
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.unchecked_transaction()?;
    let reason = match tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? {
        6 => "NULL",
        7 => "last_termination",
        _ => return Err(Error::DatabaseIncompatible),
    };
    let cursor = tx
        .query_row(
            &format!(
                "SELECT agent_id,root_id,last_seq,revoked,public_key,
                  CASE WHEN last_digest IS NOT NULL THEN lower(hex(last_digest)) END,{reason}
                  FROM evidence_agents WHERE scope=?1 AND agent_id=?2"
            ),
            params![scope, id],
            |row| {
                Ok(Cursor {
                    agent: read_agent(row)?,
                    scope: scope.clone(),
                    key_fingerprint: format!("{:x}", Sha256::digest(row.get::<_, [u8; 32]>(4)?)),
                    last_digest: row.get(5)?,
                    last_termination: row.get(6)?,
                })
            },
        )
        .optional()?
        .ok_or(Error::Missing)?;
    tx.commit()?;
    Ok(cursor)
}

struct Grant {
    agent: Agent,
    key: [u8; 32],
    digest: Option<[u8; 32]>,
    termination: Option<String>,
}

fn active(db: &Connection, scope: &str, id: &str) -> Result<Grant> {
    db.query_row(
        "SELECT agent_id,root_id,last_seq,revoked,public_key,last_digest,last_termination
         FROM evidence_agents WHERE scope=?1 AND agent_id=?2 AND revoked=0",
        [scope, id],
        |row| {
            Ok(Grant {
                agent: read_agent(row)?,
                key: row.get(4)?,
                digest: row.get(5)?,
                termination: row.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or(Error::AgentDenied)
}

impl SessionReport {
    // Require a real prior watermark for this source. A guessed older number,
    // unavailable endpoint, policy refusal or future version is not proof of
    // staleness. A mixed batch must pass all checks before it can be retired.
    fn superseded(
        &self,
        db: &Connection,
        scope: &str,
        endpoints: &Endpoints,
        agent: &Agent,
    ) -> Result<Option<Error>> {
        let mut reason = None;
        for event in &self.observations {
            let i = *endpoints
                .positions
                .get(&event.source_id)
                .ok_or(Error::InvalidInput)?;
            let item = &endpoints.items[i];
            if agent.root_id != item.root_id
                || (matches!(self.producer, Producer::DshHeadless) && item.harness != Harness::Dsh)
            {
                return Err(Error::ScopeMismatch);
            }
            if !item.accepts_evidence
                || item.memory_id != event.memory_id
                || event.version > item.version
                || event.binding_position > item.binding_position
            {
                return Err(Error::InvalidInput);
            }
            if event.version == item.version && event.binding_position == item.binding_position {
                continue;
            }
            let payload:String = db.query_row(
                "SELECT payload FROM events WHERE position=?1 AND scope=?2 AND memory_id=?3 AND version=?4",
                params![event.binding_position,scope,event.memory_id,event.version],
                |r| r.get(0)
            ).optional()?.ok_or(Error::InvalidInput)?;
            let decisions: Vec<Decision> = serde_json::from_str(&payload)?;
            let mut observed = false;
            for decision in decisions {
                observed = match decision {
                    Decision::Track(o) => {
                        o.source_id.as_str() == event.source_id
                            && o.root_id == agent.root_id
                            && matches!(o.action(), "created" | "adopted" | "confirmed")
                    }
                    Decision::Resolve(r) => r.selected_source() == Some(&event.source_id),
                    Decision::ConfirmProjection { source_id, .. } => {
                        source_id.as_str() == event.source_id
                    }
                    Decision::Projection(step)
                        if matches!(*step, crate::projection::Step::ProjectionObserved { .. }) =>
                    {
                        db.query_row(
                            "SELECT EXISTS(SELECT 1 FROM operations o JOIN plans p USING(plan_id)
                             WHERE o.position=?1 AND o.status='confirmed' AND p.binding_id=?2
                             AND p.root_id=?3 AND p.memory_id=?4 AND p.scope=?5)",
                            params![
                                event.binding_position,
                                event.source_id,
                                agent.root_id,
                                event.memory_id,
                                scope
                            ],
                            |r| r.get(0),
                        )?
                    }
                    _ => false,
                };
                if observed {
                    break;
                }
            }
            if !observed {
                return Err(Error::InvalidInput);
            }
            if event.version < item.version {
                reason = Some(Error::StaleVersion);
            } else if reason.is_none() {
                reason = Some(Error::StaleBinding);
            }
        }
        Ok(reason)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    schema_version: u32,
    project: String,
    agent_id: String,
    sequence: i64,
    #[serde(deserialize_with = "wire::object")]
    report: SessionReport,
}

fn hex<const N: usize>(s: &str) -> Result<[u8; N]> {
    if s.len() != 2 * N || !s.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
        return Err(Error::InvalidInput);
    }
    let mut result = [0; N];
    for (i, out) in result.iter_mut().enumerate() {
        *out = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|_| Error::InvalidInput)?;
    }
    Ok(result)
}

fn key(bytes: &[u8; 32]) -> Result<VerifyingKey> {
    let key = VerifyingKey::from_bytes(bytes).map_err(|_| Error::InvalidInput)?;
    if key.is_weak() {
        return Err(Error::InvalidInput);
    }
    Ok(key)
}

fn read_agent(row: &Row<'_>) -> rusqlite::Result<Agent> {
    Ok(Agent {
        agent_id: row.get(0)?,
        root_id: row.get(1)?,
        last_seq: row.get(2)?,
        revoked: row.get(3)?,
    })
}

fn scope(project: &str) -> Result<String> {
    if project.trim().is_empty() {
        return Err(Error::InvalidInput);
    }
    Ok(project_scope(project))
}

fn get_agent(db: &Connection, scope: &str, id: &str) -> Result<Agent> {
    db.query_row(
        "SELECT agent_id,root_id,last_seq,revoked FROM evidence_agents
         WHERE scope=?1 AND agent_id=?2",
        [scope, id],
        read_agent,
    )
    .optional()?
    .ok_or(Error::Missing)
}

impl<K> Store<'_, K> {
    pub fn grant_agent(&self, project: &str, root: &str, public_key: &str) -> Result<Agent> {
        let scope = scope(project)?;
        let public_key = hex::<32>(public_key)?;
        key(&public_key)?;
        let dir = super::super::diagnose::state(&self.db)?;
        let _lock = registry::read_lock(dir)?;
        let registry = registry::list(dir)?;
        let target = registry
            .roots
            .iter()
            .find(|r| r.id() == root && r.project() == project)
            .ok_or(Error::ScopeMismatch)?;
        if registry
            .roots
            .iter()
            .any(|r| r.id() != root && r.path() == target.path())
        {
            return Err(Error::ScopeMismatch);
        }
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO evidence_agents(scope,agent_id,root_id,public_key)
             VALUES(?1,?2,?3,?4) ON CONFLICT(scope,root_id,public_key) WHERE revoked=0 DO NOTHING",
            params![scope, new_id()?, root, public_key],
        )?;
        let agent = tx.query_row(
            "SELECT agent_id,root_id,last_seq,revoked FROM evidence_agents
                    WHERE scope=?1 AND root_id=?2 AND public_key=?3 AND revoked=0",
            params![scope, root, public_key],
            read_agent,
        )?;
        tx.commit()?;
        Ok(agent)
    }

    pub fn agents(&self, project: &str) -> Result<Vec<Agent>> {
        let mut stmt = self.db.prepare(
            "SELECT agent_id,root_id,last_seq,revoked FROM evidence_agents
            WHERE scope=?1 ORDER BY agent_id",
        )?;
        let rows = stmt.query_map([scope(project)?], read_agent)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn revoke_agent(&self, project: &str, id: &str) -> Result<Agent> {
        let scope = scope(project)?;
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE evidence_agents SET revoked=1 WHERE scope=?1 AND agent_id=?2",
            [&scope, id],
        )?;
        let agent = get_agent(&tx, &scope, id)?;
        tx.commit()?;
        Ok(agent)
    }

    pub fn submit_evidence(&self, project: &str, bytes: &[u8]) -> Result<SignedOutcome> {
        self.process_evidence(project, bytes, None)
    }

    /// Manager-only entry point. Approval is bound to the entire signed frame,
    /// including grant, project and sequence. Never delegate this to serve.
    pub fn terminate_evidence(
        &self,
        project: &str,
        bytes: &[u8],
        expected_digest: &str,
    ) -> Result<SignedOutcome> {
        self.process_evidence(project, bytes, Some(hex::<32>(expected_digest)?))
    }

    fn process_evidence(
        &self,
        project: &str,
        bytes: &[u8],
        approval: Option<[u8; 32]>,
    ) -> Result<SignedOutcome> {
        if bytes.len() > SIGNED_LIMIT {
            return Err(Error::InvalidInput);
        }
        let envelope: Envelope = wire::parse(bytes)?;
        if envelope.payload.len() > 64 * 1024 {
            return Err(Error::InvalidInput);
        }
        let payload: Payload = wire::parse(envelope.payload.as_bytes())?;
        if payload.schema_version != registry::SCHEMA_VERSION
            || payload.sequence <= 0
            || payload.project != project
        {
            return Err(Error::InvalidInput);
        }
        payload.report.check()?;
        let id = &payload.agent_id;
        let grant_scope = scope(project)?;
        let grant = active(&self.db, &grant_scope, id)?;
        let message = [DOMAIN, envelope.payload.as_bytes()].concat();
        let signature = Signature::from_bytes(&hex::<64>(&envelope.signature)?);
        key(&grant.key)?
            .verify_strict(&message, &signature)
            .map_err(|_| Error::AgentDenied)?;
        let hash = Sha256::digest(&message);
        let payload_digest = format!("{hash:x}");
        let digest: [u8; 32] = hash.into();
        if approval.is_some_and(|expected| expected != digest) {
            return Err(Error::InvalidInput);
        }
        // A lost acknowledgement needs only the active grant and committed
        // cursor from one read snapshot. Ingress may be offline by now.
        let terminated = |reason: String| SignedOutcome::Termination {
            agent_id: id.clone(),
            sequence: payload.sequence,
            payload_digest: payload_digest.clone(),
            reason,
        };
        let acknowledged = |termination: Option<String>| -> Result<SignedOutcome> {
            if let Some(reason) = termination {
                return Ok(terminated(reason));
            }
            Ok(SignedOutcome::Receipt(EvidenceReceipt {
                session_ref: payload.report.reference(&grant_scope, Some(id))?,
                inserted: 0,
                payload_digest: Some(payload_digest.clone()),
            }))
        };
        if payload.sequence == grant.agent.last_seq && grant.digest == Some(digest) {
            return acknowledged(grant.termination);
        }

        // Reject unauthenticated input before acquiring collector locks. Recheck
        // the grant and cursor inside the same transaction as the observation.
        self.with_endpoints(
            project,
            TransactionBehavior::Immediate,
            Some(&payload.report.ids()),
            |tx, scope, endpoints| {
                let current = active(tx, scope, id)?;
                let agent = &current.agent;
                if current.key != grant.key || agent.root_id != grant.agent.root_id {
                    return Err(Error::AgentDenied);
                }
                if payload.sequence == agent.last_seq && current.digest == Some(digest) {
                    // Another writer committed while this request waited.
                    return acknowledged(current.termination);
                }
                if agent.last_seq.checked_add(1) != Some(payload.sequence) {
                    return Err(Error::SequenceGap);
                }
                let stale = payload.report.superseded(tx, scope, &endpoints, agent)?;
                let reason = stale.as_ref().map(Error::code);
                let outcome = match (approval, stale) {
                    (None, Some(error)) => return Err(error),
                    (Some(_), None) => return Err(Error::NotStale),
                    (Some(_), Some(error)) => terminated(error.code().to_owned()),
                    (None, None) => {
                        let mut receipt =
                            payload.report.persist(tx, scope, &endpoints, Some(agent))?;
                        receipt.payload_digest = Some(payload_digest.clone());
                        SignedOutcome::Receipt(receipt)
                    }
                };
                if tx.execute(
                    "UPDATE evidence_agents SET last_seq=?3,last_digest=?4,last_termination=?6
                 WHERE scope=?1 AND agent_id=?2 AND revoked=0 AND last_seq=?5",
                    params![scope, id, payload.sequence, digest, agent.last_seq, reason],
                )? != 1
                {
                    return Err(Error::SequenceGap);
                }
                Ok(outcome)
            },
        )
    }
}
