//! One allowlisted summary per committed event. Replay and audit use the same
//! immutable decision stream, even when the vault is locked.
use super::{Decision, Store, decode};
use crate::{Error, Result, projection::Step};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct AuditEvent {
    pub position: u64,
    pub version: u64,
    pub event_id: String,
    pub memory_id: String,
    pub correlation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub causation_id: Option<String>,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict_id: Option<String>,
    /// The chosen branch may differ from the conflict used to open review.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_conflict_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resolved_conflict_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub take: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<bool>,
}

// Public Store callers can use free-form identifiers. Resolution IDs even
// contain the review token. Assign aliases in append order so references stay
// joinable across restarts without emitting those values or their hashes.
#[derive(Default)]
struct Ids(HashMap<String, usize>);

impl Ids {
    fn display(&mut self, id: &str) -> String {
        let suffix = ["op-", "observe-", "reject-", "merge-plan:", "merge-apply:"]
            .into_iter()
            .find_map(|prefix| id.strip_prefix(prefix))
            .unwrap_or(id);
        if suffix.len() == 32
            && suffix
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return id.to_owned();
        }
        let next = self.0.len() + 1;
        format!("opaque-{}", self.0.entry(id.into()).or_insert(next))
    }
}

impl<K> Store<'_, K> {
    pub fn audit(&self) -> Result<Vec<AuditEvent>> {
        let mut statement = self.db.prepare(
            "SELECT position,version,schema_version,event_id,memory_id,scope,correlation_id,
                    causation_id,collector_id,source_seq,payload FROM events ORDER BY position",
        )?;
        let mut rows = statement.query([])?;
        let mut events = Vec::new();
        let mut ids = Ids::default();
        let mut pending = HashMap::new();
        while let Some(row) = rows.next()? {
            let (batch, receipt) = decode(row)?;
            let mut event = AuditEvent {
                position: receipt.position,
                version: receipt.version,
                event_id: ids.display(&batch.event_id),
                memory_id: ids.display(&batch.memory_id),
                correlation_id: ids.display(&batch.correlation_id),
                causation_id: batch.causation_id.as_deref().map(|id| ids.display(id)),
                kind: "",
                conflict_id: None,
                selected_conflict_id: None,
                resolved_conflict_ids: Vec::new(),
                take: None,
                plan_id: None,
                operation_id: None,
                changed: None,
            };
            // A revision or ingress receipt can accompany a higher-level
            // decision. Report that decision once at its atomic position.
            let primary = batch
                .decisions
                .iter()
                .min_by_key(|d| match d {
                    Decision::Observe { .. } | Decision::Track(_) => 1,
                    Decision::Revise { .. } => 2,
                    Decision::Ingress(_) => 3,
                    _ => 0,
                })
                .ok_or(Error::DatabaseIncompatible)?;
            event.kind = match primary {
                Decision::Revise { .. } => "revise",
                Decision::Observe { .. } => "observe",
                Decision::ConfirmProjection { .. } => "confirm_projection",
                Decision::Ingress(_) => "ingress",
                Decision::Track(o) => o.action(),
                Decision::OpenConflict { conflict_id, .. } => {
                    event.conflict_id = Some(ids.display(conflict_id));
                    "conflict"
                }
                Decision::Resolve(r) => {
                    event.conflict_id = Some(ids.display(&r.conflict_id));
                    event.selected_conflict_id = r.selected_conflict().map(|id| ids.display(id));
                    event.resolved_conflict_ids =
                        r.resolved_conflicts().map(|id| ids.display(id)).collect();
                    event.take = Some(r.choice());
                    "resolve"
                }
                Decision::MergePlanned(p) => {
                    event.plan_id = Some(ids.display(&p.plan_id));
                    "merge_planned"
                }
                Decision::MergeApplied(p) => {
                    event.plan_id = Some(ids.display(&p.plan_id));
                    "merge_applied"
                }
                Decision::Projection(step) => match step.as_ref() {
                    Step::Bound { .. } => "projection_bound",
                    Step::Planned { .. } => {
                        event.plan_id = Some(event.event_id.clone());
                        "projection_planned"
                    }
                    Step::Prepared { plan_id, changed } => {
                        event.plan_id = Some(ids.display(plan_id));
                        event.operation_id = Some(event.event_id.clone());
                        pending.insert(plan_id.clone(), (event.event_id.clone(), *changed));
                        "projection_prepared"
                    }
                    Step::ProjectionObserved { plan_id } => {
                        let (operation_id, changed) =
                            pending.remove(plan_id).ok_or(Error::DatabaseIncompatible)?;
                        event.plan_id = Some(ids.display(plan_id));
                        event.operation_id = Some(operation_id);
                        event.changed = Some(changed);
                        "projection_observed"
                    }
                    Step::Rejected {
                        plan_id,
                        conflict_id,
                        ..
                    } => {
                        event.plan_id = Some(ids.display(plan_id));
                        event.conflict_id = Some(ids.display(conflict_id));
                        event.operation_id = pending.remove(plan_id).map(|(id, _)| id);
                        "projection_rejected"
                    }
                },
            };
            events.push(event);
        }
        Ok(events)
    }
}
