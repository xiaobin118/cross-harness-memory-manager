//! Durable, explicit merge plans. All selected heads are compared again under
//! the writer lock, including heads that are not the destination aggregate.
use super::derived;
use crate::{
    Error, Result,
    keys::KeyProvider,
    reconcile::new_id,
    store::{Decision, DecisionBatch, Receipt, Store},
    vault::BodyRef,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const POLICY: &str = "append-v1";

/// Public previews intentionally omit paths, body references, hashes and text.
#[derive(Debug, Serialize)]
pub struct MergePlan {
    pub plan_id: String,
    pub memory_id: String,
    pub source_ids: Vec<String>,
    pub policy: &'static str,
    pub diff: MergeDiff,
}

#[derive(Debug, Serialize)]
pub struct MergeDiff {
    pub before_version: Option<u64>,
    pub after_version: u64,
    pub appended_versions: Vec<u64>,
    pub redacted: bool,
}

/// Keep both the selection and the canonical identity to detect a changed
/// source binding. The same memory selected by two aliases is never duplicated.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    pub(crate) source_id: String,
    pub(crate) memory_id: String,
    pub(crate) version: u64,
    pub(crate) body: BodyRef,
}

impl Input {
    fn load(db: &Connection, id: &str) -> Result<(Self, String)> {
        let mut stmt = db.prepare(
            "WITH selected(memory_id) AS (
                SELECT memory_id FROM revisions WHERE memory_id=?1
                UNION SELECT memory_id FROM bindings WHERE source_id=?1
             )
             SELECT r.memory_id, r.version, r.body, r.scope,
                    EXISTS(SELECT 1 FROM conflicts c WHERE c.memory_id=r.memory_id AND c.status='open')
             FROM revisions r JOIN selected USING(memory_id)
             WHERE r.version=(SELECT max(version) FROM revisions WHERE memory_id=r.memory_id)",
        )?;
        let mut rows = stmt.query([id])?;
        let row = rows.next()?.ok_or(Error::Missing)?;
        if row.get::<_, bool>(4)? {
            return Err(Error::StaleVersion);
        }
        let input = Self {
            source_id: id.into(),
            memory_id: row.get(0)?,
            version: row.get(1)?,
            body: serde_json::from_str(&row.get::<_, String>(2)?)?,
        };
        let scope = row.get(3)?;
        if rows.next()?.is_some() {
            return Err(Error::InvalidInput);
        }
        Ok((input, scope))
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeIntent {
    pub(crate) plan_id: String,
    memory_id: String,
    scope: String,
    policy: String,
    actor: String,
    target: Option<Input>,
    sources: Vec<Input>,
    pub(crate) output: BodyRef,
}

impl MergeIntent {
    pub(crate) fn inputs(&self) -> impl Iterator<Item = &Input> {
        self.target.iter().chain(&self.sources)
    }

    /// Match the materialized approval to the original plan and the exact
    /// revision-producing event. A preview or a mutable view alone is insufficient.
    pub(crate) fn approved_position(
        &self,
        db: &Connection,
        scope: &str,
        memory: &str,
        version: u64,
    ) -> Result<Option<u64>> {
        if self.scope != scope
            || self.memory_id != memory
            || self.policy != POLICY
            || self.actor != "local-user"
            || self.inputs().count() < 2
            || self.target.as_ref().is_some_and(|t| t.memory_id != memory)
            || self.target.as_ref().map_or(0, |t| t.version).checked_add(1) != Some(version)
        {
            return Ok(None);
        }
        let preview = serde_json::to_string(&[Decision::MergePlanned(Box::new(self.clone()))])?;
        Ok(db
            .query_row(
                "SELECT a.position FROM merge_plans m
             JOIN events p ON p.position=m.position
             JOIN events a ON a.position=m.applied_position
             JOIN revisions r ON r.position=a.position AND r.memory_id=a.memory_id
             WHERE m.plan_id=?1 AND m.payload=?2 AND p.payload=?3
             AND a.memory_id=?4 AND a.version=?5 AND a.scope=?6 AND p.scope=?6
             AND r.version=?5 AND r.scope=?6
             AND a.causation_id=p.event_id AND a.correlation_id=p.correlation_id
             AND p.event_id='merge-plan:'||m.plan_id AND a.event_id='merge-apply:'||m.plan_id",
                params![
                    self.plan_id,
                    serde_json::to_string(self)?,
                    preview,
                    memory,
                    version,
                    scope
                ],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub(crate) fn bodies(&self) -> Vec<&BodyRef> {
        self.inputs()
            .map(|i| &i.body)
            .chain([&self.output])
            .collect()
    }

    fn preview(&self) -> MergePlan {
        let before_version = self.target.as_ref().map(|i| i.version);
        MergePlan {
            plan_id: self.plan_id.clone(),
            memory_id: self.memory_id.clone(),
            source_ids: self.sources.iter().map(|i| i.source_id.clone()).collect(),
            policy: POLICY,
            diff: MergeDiff {
                before_version,
                after_version: before_version.unwrap_or(0) + 1,
                appended_versions: self.sources.iter().map(|i| i.version).collect(),
                redacted: true,
            },
        }
    }

    pub(crate) fn apply(
        &self,
        tx: &Transaction<'_>,
        memory: &str,
        scope: &str,
        receipt: &Receipt,
        applied: bool,
    ) -> Result<()> {
        if self.scope != scope {
            return Err(Error::ScopeMismatch);
        }
        if self.policy != POLICY
            || self.actor != "local-user"
            || self.inputs().count() < 2
            || self
                .target
                .as_ref()
                .is_some_and(|t| t.memory_id != self.memory_id)
        {
            return Err(Error::InvalidInput);
        }
        let mut selected = HashSet::new();
        for input in self.inputs() {
            if !selected.insert(&input.memory_id)
                || (input.body.indexable().is_none() && self.output.indexable().is_some())
            {
                return Err(Error::InvalidInput);
            }
            let (current, project) = Input::load(tx, &input.source_id)?;
            if current != *input || project != scope {
                return Err(Error::StaleVersion);
            }
        }
        if self.target.is_none()
            && tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM revisions WHERE memory_id=?1)",
                [&self.memory_id],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(Error::StaleVersion);
        }
        let payload = serde_json::to_string(self)?;
        if applied {
            let expected = self.target.as_ref().map_or(1, |t| t.version + 1);
            if memory != self.memory_id || receipt.version != expected {
                return Err(Error::StaleVersion);
            }
            if tx.execute(
                "UPDATE merge_plans SET applied_position=?3
                 WHERE plan_id=?1 AND payload=?2 AND applied_position IS NULL",
                params![self.plan_id, payload, receipt.position],
            )? != 1
            {
                return Err(Error::StaleVersion);
            }
        } else {
            let owner = self.inputs().next().ok_or(Error::InvalidInput)?;
            if memory != owner.memory_id || receipt.version != owner.version {
                return Err(Error::StaleVersion);
            }
            tx.execute(
                "INSERT INTO merge_plans(plan_id,payload,position) VALUES (?1,?2,?3)",
                params![self.plan_id, payload, receipt.position],
            )?;
        }
        Ok(())
    }
}

impl<K: KeyProvider> Store<'_, K> {
    /// Append the selected revisions in order, separated by a blank line.
    /// An explicit target comes first. Preview never changes a revision.
    pub fn plan_merge(&mut self, sources: &[String], into: Option<&str>) -> Result<MergePlan> {
        if sources.len() + usize::from(into.is_some()) < 2 {
            return Err(Error::InvalidInput);
        }
        let mut selected = HashSet::new();
        let mut inputs = Vec::new();
        let mut project = None;
        for id in into.into_iter().chain(sources.iter().map(String::as_str)) {
            let (item, scope) = Input::load(&self.db, id)?;
            if !selected.insert(item.memory_id.clone()) {
                return Err(Error::InvalidInput);
            }
            if project.get_or_insert(scope.clone()) != &scope {
                return Err(Error::ScopeMismatch);
            }
            inputs.push(item);
        }

        let scope = project.ok_or(Error::InvalidInput)?;
        let mut text = String::new();
        for (n, input) in inputs.iter().enumerate() {
            // Check evidence before deriving any blob. Commit-time validation
            // alone would still leave a cross-project preview on disk.
            let snapshot = self.vault.snapshot(&input.body)?;
            if snapshot.evidence.scope.as_deref() != Some(scope.as_str()) {
                return Err(Error::ScopeMismatch);
            }
            if n > 0 {
                text.push_str("\n\n");
            }
            text.push_str(std::str::from_utf8(&snapshot.bytes).map_err(|_| Error::InvalidInput)?);
        }
        let owner = &inputs[0];
        let sensitive = inputs.iter().any(|i| i.body.indexable().is_none());
        let output = derived(self.vault, &owner.body, text, sensitive)?;
        let owner_id = owner.memory_id.clone();
        let expected = Some(owner.version);
        let target = into.map(|_| inputs.remove(0));
        let memory_id = if target.is_some() {
            owner_id.clone()
        } else {
            new_id()?
        };
        let intent = MergeIntent {
            plan_id: new_id()?,
            memory_id,
            scope: scope.clone(),
            policy: POLICY.into(),
            actor: "local-user".into(),
            target,
            sources: inputs,
            output,
        };
        let preview = intent.preview();
        let batch = DecisionBatch::scoped(
            &format!("merge-plan:{}", preview.plan_id),
            &owner_id,
            &scope,
            Decision::MergePlanned(Box::new(intent)),
        );
        self.commit_internal(expected, batch)?;
        Ok(preview)
    }

    pub fn apply_merge(&mut self, id: &str) -> Result<Receipt> {
        // Bind confirmation to the original event, not just a mutable view.
        let payload: String = self
            .db
            .query_row(
                "SELECT e.payload FROM merge_plans p JOIN events e ON p.position=e.position
             WHERE p.plan_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing)?;
        let batch: Vec<Decision> = serde_json::from_str(&payload)?;
        let [Decision::MergePlanned(intent)] = batch.as_slice() else {
            return Err(Error::InvalidInput);
        };
        if intent.plan_id != id {
            return Err(Error::InvalidInput);
        }
        let plan_event = format!("merge-plan:{id}");
        let batch = DecisionBatch::scoped(
            &format!("merge-apply:{id}"),
            &intent.memory_id,
            &intent.scope,
            Decision::MergeApplied(intent.clone()),
        )
        .and(Decision::Revise {
            body: intent.output.clone(),
        })
        .with_trace(&plan_event, &plan_event);
        self.commit_internal(intent.target.as_ref().map(|t| t.version), batch)
    }
}
