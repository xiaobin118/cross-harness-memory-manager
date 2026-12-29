//! Projection transitions are also used for offline replay. All disk evidence
//! is already in the event. No adapter, operating-system or vault calls here.
use super::{Endpoint, PATH, Plan, ProjectionReceipt, Step};
use crate::{
    Error, Result,
    store::{Decision, Receipt},
    vault::BodyRef,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{from_str, to_string};

fn one(changed: usize) -> Result<()> {
    if changed == 1 {
        Ok(())
    } else {
        Err(Error::StaleVersion)
    }
}

pub(super) fn opt(body: &Option<BodyRef>) -> Result<Option<String>> {
    Ok(body.as_ref().map(to_string).transpose()?)
}

pub(super) struct Bound {
    pub endpoint: Endpoint,
    pub memory: String,
    pub position: u64,
    pub local: Option<BodyRef>,
    pub cause: String,
    pub correlation: String,
}

pub(super) fn binding(db: &Connection, id: &str) -> Result<Bound> {
    let mut stmt = db.prepare(
        "SELECT b.memory_id,b.root_id,b.parent_id,b.position,
         CASE WHEN b.last_action='missing' THEN NULL ELSE b.last_body END,e.event_id,e.correlation_id
         FROM bindings b JOIN events e ON b.position=e.position
         WHERE b.binding_id=?1 AND b.source_id=?1 AND b.relative_path=?2 AND b.parent_id IS NOT NULL")?;
    let mut rows = stmt.query(params![id, PATH])?;
    let row = rows.next()?.ok_or(Error::Missing)?;
    let body: Option<String> = row.get(4)?;
    Ok(Bound {
        memory: row.get(0)?,
        endpoint: Endpoint {
            binding_id: id.into(),
            root_id: row.get(1)?,
            parent_id: row.get(2)?,
        },
        position: row.get(3)?,
        local: body.as_deref().map(from_str).transpose()?,
        cause: row.get(5)?,
        correlation: row.get(6)?,
    })
}

pub(super) fn clear(db: &Connection, memory: &str) -> Result<()> {
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM conflicts WHERE memory_id=?1 AND status='open')",
        [memory],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error::StaleVersion);
    }
    Ok(())
}

/// The mutable views are not write authorizations. Retrieve the original
/// preview and check the indexed target, policy, references and scope.
pub(super) fn load(db: &Connection, id: &str) -> Result<Plan> {
    let payload:String=db.query_row(
        "SELECT e.payload FROM plans p JOIN events e ON p.position=e.position WHERE p.plan_id=?1",
        [id],|r|r.get(0)).optional()?.ok_or(Error::Missing)?;
    let mut decisions: Vec<Decision> = from_str(&payload)?;
    let Some(Decision::Projection(step)) = decisions.pop() else {
        return Err(Error::InvalidInput);
    };
    let Step::Planned { plan } = *step else {
        return Err(Error::InvalidInput);
    };
    if !decisions.is_empty() || plan.plan_id != id {
        return Err(Error::InvalidInput);
    }
    let ok: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM plans WHERE plan_id=?1 AND memory_id=?2 AND binding_id=?3
         AND root_id=?4 AND parent_id=?5 AND scope=?6 AND version=?7 AND policy_version=?8
         AND baseline IS ?9 AND expected_ref=?10 AND relative_path=?11 AND harness='claude'
         AND correlation_id=?12)",
        params![
            id,
            plan.memory_id,
            plan.endpoint.binding_id,
            plan.endpoint.root_id,
            plan.endpoint.parent_id,
            plan.scope,
            plan.version,
            plan.policy,
            opt(&plan.baseline)?,
            to_string(&plan.output)?,
            PATH,
            plan.correlation
        ],
        |r| r.get(0),
    )?;
    if !ok {
        return Err(Error::StaleVersion);
    }
    Ok(*plan)
}

pub(super) fn validate(db: &Connection, plan: &Plan) -> Result<()> {
    clear(db, &plan.memory_id)?;
    let b = binding(db, &plan.endpoint.binding_id)?;
    let ok:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM revisions WHERE memory_id=?1 AND version=?2
         AND scope=?3 AND body=?4 AND version=(SELECT max(version) FROM revisions WHERE memory_id=?1))",
        params![plan.memory_id,plan.version,plan.scope,to_string(&plan.head)?],|r|r.get(0))?;
    if !ok
        || b.memory != plan.memory_id
        || b.endpoint != plan.endpoint
        || b.position != plan.watermark
        || b.local != plan.baseline
    {
        return Err(Error::StaleVersion);
    }
    Ok(())
}

pub(super) fn operation(db: &Connection, id: &str) -> Result<Option<(String, ProjectionReceipt)>> {
    Ok(db
        .query_row(
            "SELECT o.status,o.operation_id,o.position,p.version,o.changed
         FROM operations o JOIN plans p USING(plan_id) WHERE p.plan_id=?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    ProjectionReceipt {
                        operation_id: r.get(1)?,
                        position: r.get(2)?,
                        version: r.get(3)?,
                        changed: r.get(4)?,
                    },
                ))
            },
        )
        .optional()?)
}

/// Was this confirmation the binding watermark for a forward publication?
/// An undo has a receipt too. A repeated no-op can leave the old watermark
/// in place, so its receipt position need never have been a valid endpoint.
pub(crate) fn historical_publication(
    db: &Connection,
    plan_id: &str,
    position: u64,
    source: &str,
    root: &str,
) -> Result<bool> {
    let plan = match load(db, plan_id) {
        Ok(p) => p,
        Err(Error::Missing | Error::StaleVersion | Error::InvalidInput) => return Ok(false),
        Err(e) => return Err(e),
    };
    if plan.undo_of.is_some()
        || plan.output.is_none()
        || plan.endpoint.binding_id != source
        || plan.endpoint.root_id != root
    {
        return Ok(false);
    }
    let prior = db
        .query_row(
            "SELECT o.changed,prev.version,prev.payload FROM operations o
         JOIN plans p USING(plan_id)
         JOIN events c ON c.position=o.position
         JOIN events prep ON prep.event_id=o.operation_id
         JOIN events prev ON prev.position=?3 AND prev.memory_id=p.memory_id AND prev.scope=p.scope
         WHERE o.plan_id=?1 AND o.position=?2 AND o.status='confirmed' AND p.status='confirmed'
           AND o.expected_ref=p.expected_ref AND c.causation_id=o.operation_id
           AND c.memory_id=p.memory_id AND c.version=p.version AND c.scope=p.scope
           AND json_extract(prep.payload,'$[0].plan_id')=o.plan_id
           AND json_extract(prep.payload,'$[0].changed')=o.changed",
            params![plan_id, position, plan.watermark],
            |r| {
                Ok((
                    r.get::<_, bool>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((changed, version, payload)) = prior else {
        return Ok(false);
    };
    if changed || plan.baseline != plan.output || version < plan.version {
        return Ok(true);
    }
    // Mirror ProjectionObserved below. When the same bytes and version were
    // already confirmed the position was retained. An initial bind to an
    // identical file, however, still gets its first publication watermark.
    let decisions: Vec<Decision> = from_str(&payload)?;
    Ok(decisions.iter().any(|d| match d {
        Decision::Projection(step) => {
            matches!(step.as_ref(), Step::Bound { .. } | Step::Rejected { .. })
        }
        Decision::Track(o) => o.source_id.as_str() == source && o.action() != "confirmed",
        Decision::Resolve(r) => r.selected_source() != Some(source),
        _ => false,
    }))
}

impl Step {
    pub(crate) fn apply(
        &self,
        tx: &Transaction<'_>,
        memory: &str,
        scope: &str,
        receipt: &Receipt,
    ) -> Result<()> {
        let Receipt { position, version } = receipt;
        let (id, status) = match self {
            Self::Bound { endpoint, initial } => {
                clear(tx, memory)?;
                return one(tx.execute(
                    "INSERT INTO bindings(binding_id,source_id,memory_id,root_id,parent_id,relative_path,
                     version,position,last_body,last_action,last_head)
                     VALUES(?1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?6) ON CONFLICT DO NOTHING",
                    params![endpoint.binding_id,memory,endpoint.root_id,endpoint.parent_id,PATH,version,
                        position,opt(initial)?,if initial.is_none(){"missing"}else{"bound"}])?);
            }
            Self::Planned { plan } => {
                if plan.version != *version || plan.memory_id != memory || plan.scope != scope {
                    return Err(Error::StaleVersion);
                }
                validate(tx, plan)?;
                return one(tx.execute(
                    "INSERT INTO plans(plan_id,memory_id,binding_id,version,scope,harness,root_id,relative_path,
                        parent_id,policy_version,baseline,expected_ref,correlation_id,position)
                     VALUES(?1,?2,?3,?4,?5,'claude',?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![plan.plan_id,memory,plan.endpoint.binding_id,version,scope,
                        plan.endpoint.root_id,PATH,plan.endpoint.parent_id,plan.policy,opt(&plan.baseline)?,
                        to_string(&plan.output)?,plan.correlation,position])?);
            }
            Self::Prepared { plan_id, .. } => (plan_id, "prepared"),
            Self::ProjectionObserved { plan_id } => (plan_id, "confirmed"),
            Self::Rejected { plan_id, .. } => (plan_id, "rejected"),
        };
        let plan = load(tx, id)?;
        if plan.memory_id != memory || plan.scope != scope || plan.version != *version {
            return Err(Error::StaleVersion);
        }
        validate(tx, &plan)?;
        let target = &plan.endpoint.binding_id;
        match self {
            Self::Prepared { changed, .. } => {
                one(tx.execute(
                    "INSERT INTO operations(operation_id,plan_id,expected_ref,backup_ref,
                    correlation_id,position,changed) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        plan.operation_id(),
                        id,
                        to_string(&plan.output)?,
                        opt(&plan.baseline)?,
                        plan.correlation,
                        position,
                        changed
                    ],
                )?)?;
            }
            Self::ProjectionObserved { .. } => {
                one(tx.execute(
                    "UPDATE operations SET status='confirmed',position=?2
                    WHERE plan_id=?1 AND status='prepared'",
                    params![id, position],
                )?)?;
                // An undo only changes the endpoint, never the canonical body.
                one(tx.execute(
                    "UPDATE bindings SET position=CASE WHEN baseline IS ?4 AND last_body IS ?4
                     AND last_action='confirmed' AND version=?3 AND last_head=?3
                     AND EXISTS(SELECT 1 FROM operations WHERE plan_id=?6 AND changed=0)
                     THEN position ELSE ?2 END,last_head=?3,last_body=?4,last_action=?5,
                     last_rejected=0,baseline=?4,version=?3 WHERE binding_id=?1",
                    params![
                        target,
                        position,
                        version,
                        opt(&plan.output)?,
                        if plan.output.is_none() {
                            "missing"
                        } else {
                            "confirmed"
                        },
                        id
                    ],
                )?)?;
            }
            Self::Rejected {
                found,
                conflict_id,
                unreadable,
                ..
            } => {
                tx.execute(
                    "UPDATE operations SET status='rejected',position=?2
                    WHERE plan_id=?1 AND status='prepared'",
                    params![id, position],
                )?;
                // JSON null means absence. It is distinct from an empty Markdown file.
                tx.execute(
                    "INSERT INTO conflicts(conflict_id,memory_id,base,ours,theirs,position)
                     VALUES(?1,?2,?3,?4,?5,?6)",
                    params![
                        conflict_id,
                        memory,
                        to_string(&plan.baseline)?,
                        to_string(&plan.head)?,
                        to_string(found)?,
                        position
                    ],
                )?;
                one(tx.execute(
                    "UPDATE bindings SET position=?2,last_head=?3,last_body=?4,last_action=?5,
                     last_rejected=0,conflict_id=?6 WHERE binding_id=?1",
                    params![
                        target,
                        position,
                        version,
                        opt(found)?,
                        if *unreadable {
                            "unreadable"
                        } else if found.is_none() {
                            "missing"
                        } else {
                            "conflict"
                        },
                        conflict_id
                    ],
                )?)?;
            }
            _ => return Err(Error::InvalidInput),
        }
        one(tx.execute(
            "UPDATE plans SET status=?2 WHERE plan_id=?1 AND
            ((?2='prepared' AND status='planned') OR (?2='confirmed' AND status='prepared')
              OR (?2='rejected' AND status IN ('planned','prepared')))",
            params![id, status],
        )?)
    }
}
