//! Local root grants. The signer owns its key. CHM stores only the public key.
//! Each grant has its own durable sequence, independent of collector offsets.
use super::{EvidenceReceipt, SessionReport, Store, wire};
use crate::{Error, Result, model::project_scope, reconcile::new_id, registry};
use ed25519_dalek::{Signature, VerifyingKey};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SIGNED_LIMIT: usize = 128 * 1024;
const DOMAIN: &[u8] = b"chm-evidence-v1\n";

#[derive(Serialize)]
pub struct Agent {
    pub agent_id: String,
    pub root_id: String,
    pub last_seq: i64,
    pub revoked: bool,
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

    pub fn submit_evidence(&self, project: &str, bytes: &[u8]) -> Result<EvidenceReceipt> {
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
        let (public_key, last_seq, last_digest) = self
            .db
            .query_row(
                "SELECT public_key,last_seq,last_digest FROM evidence_agents
             WHERE scope=?1 AND agent_id=?2 AND revoked=0",
                params![grant_scope, id],
                |r| {
                    Ok((
                        r.get::<_, [u8; 32]>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<[u8; 32]>>(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or(Error::AgentDenied)?;
        let message = [DOMAIN, envelope.payload.as_bytes()].concat();
        let signature = Signature::from_bytes(&hex::<64>(&envelope.signature)?);
        key(&public_key)?
            .verify_strict(&message, &signature)
            .map_err(|_| Error::AgentDenied)?;
        let hash = Sha256::digest(&message);
        let payload_digest = format!("{hash:x}");
        let digest: [u8; 32] = hash.into();
        // A lost acknowledgement needs only the active grant and committed
        // cursor from one read snapshot. Ingress may be offline by now.
        let acknowledged = || -> Result<EvidenceReceipt> {
            Ok(EvidenceReceipt {
                session_ref: payload.report.reference(&grant_scope, Some(id))?,
                inserted: 0,
                payload_digest: Some(payload_digest.clone()),
            })
        };
        if payload.sequence == last_seq && last_digest == Some(digest) {
            return acknowledged();
        }

        // Reject unauthenticated input before acquiring collector locks. Recheck
        // the grant and cursor inside the same transaction as the observation.
        self.with_endpoints(
            project,
            TransactionBehavior::Immediate,
            Some(&payload.report.ids()),
            |tx, scope, endpoints| {
                let (agent, previous): (Agent, Option<[u8; 32]>) = tx
                    .query_row(
                        "SELECT agent_id,root_id,last_seq,revoked,last_digest FROM evidence_agents
                 WHERE scope=?1 AND agent_id=?2 AND public_key=?3 AND revoked=0",
                        params![scope, id, public_key],
                        |r| Ok((read_agent(r)?, r.get(4)?)),
                    )
                    .optional()?
                    .ok_or(Error::AgentDenied)?;
                if payload.sequence == agent.last_seq && previous == Some(digest) {
                    // Another writer committed while this request waited.
                    return acknowledged();
                }
                if agent.last_seq.checked_add(1) != Some(payload.sequence) {
                    return Err(Error::SequenceGap);
                }
                let mut receipt = payload
                    .report
                    .persist(tx, scope, &endpoints, Some(&agent))?;
                if tx.execute(
                    "UPDATE evidence_agents SET last_seq=?3,last_digest=?4
                 WHERE scope=?1 AND agent_id=?2 AND revoked=0 AND last_seq=?5",
                    params![scope, id, payload.sequence, digest, agent.last_seq],
                )? != 1
                {
                    return Err(Error::SequenceGap);
                }
                receipt.payload_digest = Some(payload_digest.clone());
                Ok(receipt)
            },
        )
    }
}
