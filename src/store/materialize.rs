use super::{Decision, DecisionBatch, Receipt};
use crate::{Error, Result};
use rusqlite::{Transaction, params};
use serde_json::to_string;

/// Commit and replay both derive the same views from a single event.
pub(super) fn apply(
    tx: &Transaction<'_>,
    batch: &DecisionBatch,
    receipt: &Receipt,
    mut index_text: Option<&str>,
) -> Result<()> {
    let memory = &batch.memory_id;
    let Receipt { version, position } = receipt;
    match batch.decisions.as_slice() {
        [Decision::MergePlanned(_)] => {}
        [Decision::MergeApplied(plan), Decision::Revise { body }] if body == &plan.output => {}
        [Decision::Resolve(r)] if r.revision().is_none() => {}
        [Decision::Resolve(r), Decision::Revise { body }] if r.revision() == Some(body) => {}
        decisions
            if decisions.iter().any(|d| {
                matches!(
                    d,
                    Decision::Resolve(_) | Decision::MergePlanned(_) | Decision::MergeApplied(_)
                )
            }) =>
        {
            return Err(Error::InvalidInput);
        }
        _ => {}
    }
    for decision in &batch.decisions {
        match decision {
            Decision::Ingress(delivery) => {
                if batch.event_id != delivery.event_id
                    || batch.stream.as_ref().map(|(s, n)| (s.as_str(), *n))
                        != Some((delivery.collector_id.as_str(), delivery.seq))
                {
                    return Err(Error::InvalidInput);
                }
            }
            Decision::Projection(step) => step.apply(tx, memory, &batch.scope, receipt)?,
            Decision::Resolve(r) => r.apply(tx, memory, &batch.scope, receipt)?,
            Decision::MergePlanned(plan) => plan.apply(tx, memory, &batch.scope, receipt, false)?,
            Decision::MergeApplied(plan) => plan.apply(tx, memory, &batch.scope, receipt, true)?,
            Decision::Track(observation) => observation.apply(tx, memory, receipt)?,
            Decision::Revise { body } => {
                if body.indexable().is_some() != index_text.is_some() {
                    return Err(Error::InvalidInput);
                }
                tx.execute(
                    "INSERT INTO revisions(memory_id, version, scope, body, position)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![memory, version, batch.scope, to_string(body)?, position],
                )?;
                tx.execute("DELETE FROM memory_fts WHERE memory_id = ?1", [memory])?;
                if let Some(text) = index_text.take() {
                    tx.execute(
                        "INSERT INTO memory_fts(memory_id, scope, body) VALUES (?1, ?2, ?3)",
                        params![memory, batch.scope, text],
                    )?;
                }
            }
            Decision::Observe { source_id, .. } => {
                // A new observation cannot acknowledge a projection or move its baseline.
                let changed = tx.execute(
                    "INSERT INTO bindings(binding_id, memory_id, source_id, version, position)
                     VALUES (?1, ?2, ?1, ?3, ?4)
                     ON CONFLICT(source_id) DO UPDATE SET position = excluded.position
                     WHERE bindings.memory_id = excluded.memory_id",
                    params![source_id.as_str(), memory, version, position],
                )?;
                if changed != 1 {
                    return Err(Error::ScopeMismatch);
                }
            }
            Decision::ConfirmProjection { source_id, body } => {
                let changed = tx.execute(
                    "UPDATE bindings SET baseline = ?1, version = ?2, position = ?3,
                     last_body=?1, last_rejected=0, last_action='confirmed',
                     last_head=CASE WHEN root_id IS NOT NULL THEN ?2 END
                     WHERE source_id = ?4 AND memory_id = ?5",
                    params![
                        to_string(body)?,
                        version,
                        position,
                        source_id.as_str(),
                        memory
                    ],
                )?;
                if changed != 1 {
                    return Err(Error::InvalidInput);
                }
            }
            Decision::OpenConflict {
                conflict_id,
                base,
                ours,
                theirs,
            } => {
                tx.execute(
                    "INSERT INTO conflicts(conflict_id, memory_id, base, ours, theirs, position)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        conflict_id,
                        memory,
                        to_string(base)?,
                        to_string(ours)?,
                        to_string(theirs)?,
                        position
                    ],
                )?;
            }
        }
    }
    if index_text.is_some() {
        return Err(Error::InvalidInput);
    }
    if let Some((collector, seq)) = &batch.stream {
        tx.execute(
            "INSERT INTO consumer_cursors(collector_id, seq, position) VALUES (?1, ?2, ?3)
             ON CONFLICT(collector_id) DO UPDATE SET seq = excluded.seq, position = excluded.position",
            params![collector, seq, position],
        )?;
    }
    Ok(())
}
