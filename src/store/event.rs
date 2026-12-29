use crate::{
    Error, Result,
    keys::KeyProvider,
    model::{SourceId, project_scope},
    vault::{BodyRef, Vault},
};
use serde::{Deserialize, Serialize};

/// One event owns one memory's atomic decisions. An observation and its
/// resulting edit can be retried without splitting them across transactions.
#[derive(Clone, PartialEq, Eq)]
pub struct DecisionBatch {
    pub(super) event_id: String,
    pub(super) memory_id: String,
    pub(super) scope: String,
    pub(super) correlation_id: String,
    pub(super) causation_id: Option<String>,
    pub(super) stream: Option<(String, u64)>,
    pub(super) decisions: Vec<Decision>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Decision {
    Ingress(Box<crate::collector::Delivery>),
    Projection(Box<crate::projection::Step>),
    Resolve(Box<crate::review::Resolution>),
    MergePlanned(Box<crate::review::MergeIntent>),
    MergeApplied(Box<crate::review::MergeIntent>),
    Track(crate::reconcile::Observation),
    Revise {
        body: BodyRef,
    },
    Observe {
        source_id: SourceId,
        body: BodyRef,
    },
    ConfirmProjection {
        source_id: SourceId,
        body: BodyRef,
    },
    OpenConflict {
        conflict_id: String,
        base: BodyRef,
        ours: BodyRef,
        theirs: BodyRef,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Receipt {
    pub position: u64,
    pub version: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Revision {
    pub version: u64,
    pub body: BodyRef,
}

impl DecisionBatch {
    /// Pass opaque identifiers. Do not use paths or titles as event metadata.
    pub fn new(event_id: &str, memory_id: &str, project: &str, decision: Decision) -> Self {
        Self::scoped(event_id, memory_id, &project_scope(project), decision)
    }

    pub(crate) fn scoped(event_id: &str, memory_id: &str, scope: &str, decision: Decision) -> Self {
        Self {
            event_id: event_id.into(),
            memory_id: memory_id.into(),
            scope: scope.into(),
            correlation_id: event_id.into(),
            causation_id: None,
            stream: None,
            decisions: vec![decision],
        }
    }

    pub fn and(mut self, decision: Decision) -> Self {
        self.decisions.push(decision);
        self
    }

    pub fn with_stream(mut self, collector_id: &str, seq: u64) -> Self {
        self.stream = Some((collector_id.into(), seq));
        self
    }

    pub fn with_trace(mut self, correlation_id: &str, causation_id: &str) -> Self {
        self.correlation_id = correlation_id.into();
        self.causation_id = Some(causation_id.into());
        self
    }

    pub(super) fn next_version(&self, current: Option<u64>) -> Result<u64> {
        let revisions = self
            .decisions
            .iter()
            .filter(|d| matches!(d, Decision::Revise { .. }))
            .count();
        match revisions {
            0 => current.ok_or(Error::StaleVersion),
            1 => current
                .unwrap_or_default()
                .checked_add(1)
                .ok_or(Error::InvalidInput),
            _ => Err(Error::InvalidInput),
        }
    }

    pub(super) fn validate(&self) -> Result<()> {
        fn id(s: &str) -> Result<()> {
            if s.is_empty()
                || s.len() > 128
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b))
            {
                return Err(Error::InvalidInput);
            }
            Ok(())
        }
        id(&self.event_id)?;
        id(&self.memory_id)?;
        id(&self.correlation_id)?;
        if let Some(cause) = &self.causation_id {
            id(cause)?;
        }
        if let Some((collector, seq)) = &self.stream {
            id(collector)?;
            if *seq == 0 || *seq > i64::MAX as u64 {
                return Err(Error::InvalidInput);
            }
        }
        for decision in &self.decisions {
            if let Decision::OpenConflict { conflict_id, .. } = decision {
                id(conflict_id)?;
            }
        }
        Ok(())
    }

    /// Resolve every reference before taking SQLite's writer lock. Only an
    /// ordinary, verified canonical body can supply the replayable FTS input.
    pub(super) fn prepare<K: KeyProvider>(&self, vault: &Vault<K>) -> Result<Option<String>> {
        let load = |body: &BodyRef| {
            let snapshot = vault.snapshot(body)?;
            if snapshot.evidence.scope.as_deref() != Some(self.scope.as_str()) {
                return Err(Error::ScopeMismatch);
            }
            Ok(snapshot)
        };
        let mut text = None;
        for decision in &self.decisions {
            match decision {
                Decision::Ingress(delivery) => {
                    if let Some(body) = delivery.body() {
                        let snapshot = load(body)?;
                        if snapshot.source_id != delivery.source_id
                            || snapshot.evidence.root_id != delivery.root_id
                        {
                            return Err(Error::ScopeMismatch);
                        }
                    }
                }
                Decision::Projection(step) => step.verify(vault, &self.scope)?,
                Decision::Resolve(resolution) => {
                    for body in resolution.bodies() {
                        load(body)?;
                    }
                }
                Decision::MergePlanned(plan) | Decision::MergeApplied(plan) => {
                    for body in plan.bodies() {
                        load(body)?;
                    }
                }
                Decision::Track(observation) => {
                    if let Some(body) = &observation.local {
                        let snapshot = load(body)?;
                        if snapshot.source_id != observation.source_id
                            || snapshot.evidence.root_id != observation.root_id
                        {
                            return Err(Error::ScopeMismatch);
                        }
                    }
                }
                Decision::Revise { body } => {
                    let snapshot = load(body)?;
                    if body.indexable().is_some() {
                        text = Some(
                            String::from_utf8(snapshot.bytes).map_err(|_| Error::InvalidInput)?,
                        );
                    }
                }
                Decision::Observe { source_id, body }
                | Decision::ConfirmProjection { source_id, body } => {
                    if load(body)?.source_id != *source_id {
                        return Err(Error::ScopeMismatch);
                    }
                }
                Decision::OpenConflict {
                    base, ours, theirs, ..
                } => {
                    for body in [base, ours, theirs] {
                        load(body)?;
                    }
                }
            }
        }
        Ok(text)
    }
}
