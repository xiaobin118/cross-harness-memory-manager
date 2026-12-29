//! Decisions over the complete set of open branches of one memory.
//! User text is never serialized into a decision or used as an event ID.
mod merge;
pub use merge::{MergeDiff, MergeIntent, MergePlan};

use crate::{
    Error, Result,
    keys::KeyProvider,
    model::{ResourceRole, SnapshotInput, SourceId},
    reconcile::new_id,
    store::{Decision, DecisionBatch, Receipt, Store},
    vault::{BodyRef, Vault},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A generated snapshot carries a distinct identity. The event contains its
/// parents; it is never attributed to a file read from a harness.
fn derived<K: KeyProvider>(
    vault: &Vault<K>,
    base: &BodyRef,
    text: String,
    sensitive: bool,
) -> Result<BodyRef> {
    let parent = vault.snapshot(base)?;
    let mut evidence = parent.evidence;
    evidence.root_id = format!("manager-{}", new_id()?);
    evidence.relative_path = "revision.md".into();
    evidence.role = ResourceRole::ManagerRevision;
    let id = SourceId::derive(&evidence.root_id, &evidence.relative_path)?;
    vault.put(SnapshotInput::capture(
        id,
        evidence,
        text.into_bytes(),
        sensitive || parent.must_seal,
    )?)
}

pub enum Choice {
    Central,
    Source(Option<String>),
    Text(String),
}

#[derive(Debug, Serialize)]
pub struct ConflictView {
    pub conflict_id: String,
    pub memory_id: String,
    pub version: u64,
    pub source_ids: Vec<String>,
    pub token: String,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
struct Branch {
    conflict_id: String,
    source_id: Option<String>,
    base: Option<BodyRef>,
    ours: BodyRef,
    theirs: Option<BodyRef>,
    event_id: String,
    correlation_id: String,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
struct Inputs {
    memory_id: String,
    scope: String,
    version: u64,
    head: BodyRef,
    branches: Vec<Branch>,
    positions: Vec<(String, u64)>,
}

impl Inputs {
    /// Called under a read snapshot for preview, and again inside the
    /// immediate transaction before closing any conflict or changing a head.
    fn read(db: &Connection, id: &str) -> Result<Self> {
        let (memory_id, scope, version, body): (String, String, u64, String) = db
            .query_row(
                "SELECT r.memory_id,r.scope,r.version,r.body FROM conflicts c
             JOIN revisions r USING(memory_id)
             WHERE c.conflict_id=?1 AND c.status='open' ORDER BY version DESC LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?
            .ok_or(Error::StaleVersion)?;
        let mut stmt = db.prepare(
            "SELECT c.conflict_id,b.source_id,c.base,c.ours,c.theirs,e.event_id,e.correlation_id
             FROM conflicts c JOIN events e ON c.position=e.position
             LEFT JOIN bindings b ON b.conflict_id=c.conflict_id AND b.memory_id=c.memory_id
             WHERE c.memory_id=?1 AND c.status='open' ORDER BY c.conflict_id",
        )?;
        let mut rows = stmt.query([&memory_id])?;
        let mut branches = Vec::new();
        while let Some(row) = rows.next()? {
            let body = |i: usize| -> Result<Option<BodyRef>> {
                Ok(serde_json::from_str(&row.get::<_, String>(i)?)?)
            };
            branches.push(Branch {
                conflict_id: row.get(0)?,
                source_id: row.get(1)?,
                base: body(2)?,
                ours: body(3)?.ok_or(Error::InvalidInput)?,
                theirs: body(4)?,
                event_id: row.get(5)?,
                correlation_id: row.get(6)?,
            });
        }
        let mut stmt = db.prepare(
            "SELECT binding_id,position FROM bindings WHERE memory_id=?1 ORDER BY binding_id",
        )?;
        let positions = stmt
            .query_map([&memory_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            memory_id,
            scope,
            version,
            head: serde_json::from_str(&body)?,
            branches,
            positions,
        })
    }

    fn token(&self, id: &str) -> Result<String> {
        let bytes = serde_json::to_vec(&("review-v1", id, self))?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    fn view(&self, id: &str) -> Result<ConflictView> {
        Ok(ConflictView {
            conflict_id: id.into(),
            memory_id: self.memory_id.clone(),
            version: self.version,
            source_ids: self
                .branches
                .iter()
                .filter(|b| b.theirs.is_some())
                .filter_map(|b| b.source_id.clone())
                .collect(),
            token: self.token(id)?,
        })
    }

    fn bodies(&self) -> impl Iterator<Item = &BodyRef> {
        std::iter::once(&self.head).chain(
            self.branches
                .iter()
                .flat_map(|b| b.base.iter().chain([&b.ours]).chain(&b.theirs)),
        )
    }

    fn select(&self, choice: &Choice) -> Result<Take> {
        Ok(match choice {
            Choice::Central => Take::Central,
            Choice::Text(text) if !text.trim().is_empty() => Take::Text,
            Choice::Text(_) => return Err(Error::InvalidInput),
            Choice::Source(source) => {
                let branch = match source {
                    None if self.branches.len() == 1 => &self.branches[0],
                    Some(id) => self
                        .branches
                        .iter()
                        .find(|b| b.source_id.as_ref() == Some(id))
                        .ok_or(Error::InvalidInput)?,
                    _ => return Err(Error::InvalidInput),
                };
                Take::Source(branch.conflict_id.clone())
            }
        })
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Take {
    Central,
    Source(String),
    Text,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolution {
    actor: String,
    pub(crate) conflict_id: String,
    inputs: Inputs,
    take: Take,
    output: BodyRef,
}

impl Resolution {
    pub(crate) fn selected_source(&self) -> Option<&str> {
        let id = self.selected_conflict()?;
        self.inputs
            .branches
            .iter()
            .find(|b| b.conflict_id == id)?
            .source_id
            .as_deref()
    }

    pub(crate) fn selected_conflict(&self) -> Option<&str> {
        match &self.take {
            Take::Source(id) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn resolved_conflicts(&self) -> impl Iterator<Item = &str> {
        self.inputs.branches.iter().map(|b| b.conflict_id.as_str())
    }

    pub(crate) fn choice(&self) -> &'static str {
        match self.take {
            Take::Central => "central",
            Take::Source(_) => "source",
            Take::Text => "text",
        }
    }

    pub(crate) fn bodies(&self) -> impl Iterator<Item = &BodyRef> {
        self.inputs.bodies().chain([&self.output])
    }
    pub(crate) fn revision(&self) -> Option<&BodyRef> {
        (self.output != self.inputs.head).then_some(&self.output)
    }

    pub(crate) fn apply(
        &self,
        tx: &Transaction<'_>,
        memory: &str,
        scope: &str,
        receipt: &Receipt,
    ) -> Result<()> {
        if memory != self.inputs.memory_id
            || scope != self.inputs.scope
            || self.inputs != Inputs::read(tx, &self.conflict_id)?
        {
            return Err(Error::StaleVersion);
        }
        if self.actor != "local-user" {
            return Err(Error::InvalidInput);
        }
        let selected = self.selected_conflict();
        for branch in &self.inputs.branches {
            let accepted = selected == Some(branch.conflict_id.as_str());
            let changed = tx.execute(
                "UPDATE conflicts SET status='resolved' WHERE conflict_id=?1 AND status='open'",
                [&branch.conflict_id],
            )?;
            if changed != 1 {
                return Err(Error::StaleVersion);
            }
            if let Some(source) = &branch.source_id {
                // A rejected value is processed, but it is not a new common
                // baseline. Confirming the chosen source advances both.
                let changed = tx.execute(
                    "UPDATE bindings SET position=?1,last_head=?2,conflict_id=NULL,last_rejected=NOT ?3,
                     last_action=CASE WHEN ?3 THEN 'confirmed' ELSE 'rejected' END,
                     version=CASE WHEN ?3 THEN ?2 ELSE version END,
                     baseline=CASE WHEN ?3 THEN last_body ELSE baseline END
                     WHERE memory_id=?4 AND source_id=?5 AND conflict_id=?6 AND last_body IS ?7",
                    params![
                        receipt.position,
                        receipt.version,
                        accepted,
                        memory,
                        source,
                        branch.conflict_id,
                        branch.theirs.as_ref().map(serde_json::to_string).transpose()?
                    ],
                )?;
                if changed != 1 {
                    return Err(Error::StaleVersion);
                }
            }
        }
        // Keep outstanding work as an intent. A later writer must still
        // validate ownership, policy, expected bytes and the current version.
        tx.execute(
            "INSERT INTO projection_intents(binding_id,memory_id,version,position)
             SELECT binding_id,memory_id,?2,?3 FROM bindings WHERE memory_id=?1
             AND last_body IS NOT ?4 AND last_action NOT IN ('missing','unreadable','review')",
            params![
                memory,
                receipt.version,
                receipt.position,
                serde_json::to_string(&self.output)?
            ],
        )?;
        Ok(())
    }
}

impl<K: KeyProvider> Store<'_, K> {
    pub fn conflict(&self, id: &str) -> Result<ConflictView> {
        let tx = self.db.unchecked_transaction()?;
        Inputs::read(&tx, id)?.view(id)
    }

    pub fn conflicts(&self) -> Result<Vec<ConflictView>> {
        let tx = self.db.unchecked_transaction()?;
        let mut stmt = tx.prepare(
            "SELECT conflict_id FROM conflicts WHERE status='open' ORDER BY position,conflict_id",
        )?;
        let mut rows = stmt.query([])?;
        let mut views = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            views.push(Inputs::read(&tx, &id)?.view(&id)?);
        }
        Ok(views)
    }

    /// Retried custom text is compared with the authenticated result. No
    /// plaintext equality tag for sensitive material enters SQLite.
    fn previous_resolution(
        &self,
        id: &str,
        event: &str,
        choice: &Choice,
    ) -> Result<Option<Receipt>> {
        let prior: Option<(String, Receipt)> = self
            .db
            .query_row(
                "SELECT payload,position,version FROM events WHERE event_id=?1",
                [event],
                |r| {
                    Ok((
                        r.get(0)?,
                        Receipt {
                            position: r.get(1)?,
                            version: r.get(2)?,
                        },
                    ))
                },
            )
            .optional()?;
        let Some((payload, receipt)) = prior else {
            return Ok(None);
        };
        let decisions: Vec<Decision> = serde_json::from_str(&payload)?;
        let Some(Decision::Resolve(r)) = decisions.first() else {
            return Err(Error::EventIdConflict);
        };
        if r.conflict_id != id
            || r.inputs.select(choice)? != r.take
            || matches!(choice,Choice::Text(text) if self.vault.get(&r.output)?!=text.as_bytes())
        {
            return Err(Error::EventIdConflict);
        }
        Ok(Some(receipt))
    }

    pub fn resolve(&mut self, id: &str, expected: &str, choice: Choice) -> Result<Receipt> {
        if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::StaleVersion);
        }
        let event = format!("resolve:{expected}");
        let inputs = {
            let tx = self.db.unchecked_transaction()?;
            if let Some(prior) = self.previous_resolution(id, &event, &choice)? {
                return Ok(prior);
            }
            Inputs::read(&tx, id)?
        };
        if inputs.token(id)? != expected {
            return Err(Error::StaleVersion);
        }
        let take = inputs.select(&choice)?;
        let output = match &take {
            Take::Central => inputs.head.clone(),
            Take::Source(key) => inputs
                .branches
                .iter()
                .find(|b| &b.conflict_id == key)
                .ok_or(Error::InvalidInput)?
                .theirs
                .clone()
                .ok_or(Error::InvalidInput)?,
            Take::Text => {
                let Choice::Text(text) = &choice else {
                    return Err(Error::InvalidInput);
                };
                // Check every parent before creating any derived blob. A
                // damaged read model must not produce a cross-project copy.
                for body in inputs.bodies() {
                    if self.vault.snapshot(body)?.evidence.scope.as_ref() != Some(&inputs.scope) {
                        return Err(Error::ScopeMismatch);
                    }
                }
                let sensitive = inputs.bodies().any(|body| body.indexable().is_none());
                derived(self.vault, &inputs.head, text.clone(), sensitive)?
            }
        };
        let review = Box::new(Resolution {
            actor: "local-user".into(),
            conflict_id: id.into(),
            inputs,
            take,
            output,
        });
        let cause = review
            .inputs
            .branches
            .iter()
            .find(|b| b.conflict_id == id)
            .ok_or(Error::StaleVersion)?;
        let expected_version = review.inputs.version;
        let memory = review.inputs.memory_id.clone();
        let scope = review.inputs.scope.clone();
        let trace = (cause.correlation_id.clone(), cause.event_id.clone());
        let revision = review.revision().cloned();
        let mut batch = DecisionBatch::scoped(&event, &memory, &scope, Decision::Resolve(review))
            .with_trace(&trace.0, &trace.1);
        if let Some(body) = revision {
            batch = batch.and(Decision::Revise { body });
        }
        match self.commit_internal(Some(expected_version), batch) {
            // Concurrent identical text submissions may have allocated
            // different blob names before the first transaction committed.
            Err(Error::EventIdConflict) => self
                .previous_resolution(id, &event, &choice)?
                .ok_or(Error::EventIdConflict),
            result => result,
        }
    }
}
