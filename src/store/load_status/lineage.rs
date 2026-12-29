//! A local approval identifies the exact parents. It does not waive their
//! current restrictions, confer read rights, or imply that a parent was read.
use super::diagnose::{self, Assessment};
use crate::{Result, store::Decision, vault::BodyRef};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Serialize)]
pub struct Lineage {
    pub merge_plan_id: String,
    pub decision_position: u64,
    pub inputs: Vec<LineageInput>,
}

#[derive(Clone, Serialize)]
pub struct LineageInput {
    pub memory_id: String,
    pub version: u64,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub blockers: BTreeSet<&'static str>,
}

/// The inventory can be seeded from a projection before a failed scan.
/// Always require a clean stream too. A missing sidecar cannot establish
/// that the observations are current.
#[derive(Default)]
struct Capture {
    clean: HashSet<String>,
    present: HashMap<String, (String, String)>,
}

impl Capture {
    fn read(db: &Connection, sources: &HashSet<&str>) -> Result<Self> {
        let path = diagnose::state(db)?.join("ingress.sqlite3");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let queue = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let tx = queue.unchecked_transaction()?;
        let clean = crate::collector::stream_health(&tx)?
            .into_iter()
            .filter_map(|(id, status)| status.clean().then_some(id))
            .collect();
        let present = tx
            .prepare(
                "SELECT source_id,root_id,last_body FROM inventory
             WHERE source_id IN (SELECT value FROM json_each(?1))
             AND json_extract(sample,'$.present')=last_body",
            )?
            .query_map([serde_json::to_string(sources)?], |r| {
                Ok((r.get(0)?, (r.get(1)?, r.get(2)?)))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self { clean, present })
    }

    fn matches(&self, source: &str, root: &str, body: &str) -> bool {
        self.clean.contains(root)
            && self
                .present
                .get(source)
                .is_some_and(|(r, b)| r == root && b == body)
    }
}

/// An explicit --into advances the target itself. Verify its prior revision
/// as an input, while checking the current target's bindings and restrictions.
/// Only observed or explicitly selected source branches qualify as leaves.
fn verified_origin(
    db: &Connection,
    scope: &str,
    input: &LineageInput,
    body: &BodyRef,
    state: &Assessment,
    capture: &Capture,
) -> Result<bool> {
    let encoded = serde_json::to_string(body)?;
    // Most parents are still their own head. Reuse the validated event and
    // binding from diagnosis instead of doing an SQL lookup per input.
    if state.report.version == input.version {
        return Ok(state.origin_source.as_ref().is_some_and(|source| {
            state
                .roots
                .get(source)
                .is_some_and(|root| capture.matches(source, root, &encoded))
        }));
    }
    let payload: Option<String> = db
        .query_row(
            "SELECT e.payload FROM revisions r JOIN events e USING(position)
         WHERE r.scope=?1 AND r.memory_id=?2 AND r.version=?3 AND r.body=?4
           AND e.scope=r.scope AND e.memory_id=r.memory_id AND e.version=r.version",
            params![scope, input.memory_id, input.version, encoded],
            |r| r.get(0),
        )
        .optional()?;
    let Some(payload) = payload else {
        return Ok(false);
    };
    let decisions: Vec<Decision> = serde_json::from_str(&payload)?;
    Ok(
        diagnose::origin(&decisions, body).is_some_and(|(source, expected)| {
            state.roots.get(source).is_some_and(|root| {
                expected.is_none_or(|r| r == root) && capture.matches(source, root, &encoded)
            })
        }),
    )
}

#[derive(Default)]
pub(super) struct Checks {
    pub outputs: HashMap<String, Lineage>,
    capture: Capture,
}

impl Checks {
    /// Sender submissions normally name only the output. Expand that selection
    /// to its parents in one batch, never to the rest of the project.
    pub fn read(db: &Connection, scope: &str, heads: &HashMap<String, Assessment>) -> Result<Self> {
        let merges: Vec<_> = heads
            .values()
            .filter_map(|a| a.merge.as_deref().map(|m| (a, m)))
            .collect();
        if merges.is_empty() {
            return Ok(Self::default());
        }
        let ids: HashSet<_> = merges
            .iter()
            .flat_map(|(_, m)| m.inputs().map(|i| i.memory_id.as_str()))
            .collect();
        let missing: HashSet<_> = ids
            .iter()
            .copied()
            .filter(|id| !heads.contains_key(*id))
            .collect();
        let parents: HashMap<_, _> = if missing.is_empty() {
            HashMap::new()
        } else {
            diagnose::assessments(db, scope, Some(&missing), false)?
                .into_iter()
                .map(|a| (a.report.memory_id.clone(), a))
                .collect()
        };
        let parent = |id: &str| heads.get(id).or_else(|| parents.get(id));
        let sources: HashSet<_> = merges
            .iter()
            .map(|(a, _)| *a)
            .chain(ids.iter().filter_map(|id| parent(id)))
            .flat_map(|a| a.roots.keys().map(String::as_str))
            .collect();
        let capture = Capture::read(db, &sources)?;
        let mut outputs = HashMap::new();
        for (head, plan) in merges {
            let output = &head.report.memory_id;
            let Some(decision_position) =
                plan.approved_position(db, scope, output, head.report.version)?
            else {
                continue;
            };
            let mut inputs = Vec::new();
            for i in plan.inputs() {
                let mut entry = LineageInput {
                    memory_id: i.memory_id.clone(),
                    version: i.version,
                    blockers: BTreeSet::new(),
                };
                let Some(a) = parent(&i.memory_id) else {
                    // No matching project head. Do not disclose the unresolved ID.
                    inputs.clear();
                    break;
                };
                let target = i.memory_id == *output;
                if !target {
                    entry.blockers.extend(a.report.reasons.iter().copied());
                    if a.report.version != i.version || a.body != i.body {
                        entry.blockers.insert("changed-revision");
                    }
                }
                if i.body.indexable().is_none() {
                    entry.blockers.insert("restricted");
                }
                if a.roots.values().any(|r| !capture.clean.contains(r)) {
                    entry.blockers.insert("capture-not-current");
                }
                if (i.source_id != i.memory_id && !a.roots.contains_key(&i.source_id))
                    || (entry.blockers.is_empty()
                        && !verified_origin(db, scope, &entry, &i.body, a, &capture)?)
                {
                    entry.blockers.insert("unverified-source");
                }
                inputs.push(entry);
            }
            if !inputs.is_empty() {
                outputs.insert(
                    output.clone(),
                    Lineage {
                        merge_plan_id: plan.plan_id.clone(),
                        decision_position,
                        inputs,
                    },
                );
            }
        }
        Ok(Self { outputs, capture })
    }

    pub fn blockers(
        &self,
        head: &Assessment,
        source: &str,
        root: &str,
        published_body: Option<&str>,
        active_grant: bool,
    ) -> Vec<&'static str> {
        let mut reasons = head.report.reasons.clone();
        if let Some(lineage) = self.outputs.get(&head.report.memory_id) {
            // Only an approved merge can explain a manager-originated head.
            // Never waive an ambiguous or unregistered binding of that memory.
            if !head.invalid_binding {
                reasons.retain(|r| *r != "unverified-source");
            }
            if lineage.inputs.iter().any(|i| !i.blockers.is_empty()) {
                reasons.push("input-blocked");
            }
        } else {
            reasons.push("unverified-merge");
        }
        match published_body {
            None => reasons.push("publication-required"),
            Some(body) if !self.capture.matches(source, root, body) => {
                reasons.push("capture-not-current")
            }
            Some(_) => {}
        }
        if !active_grant {
            reasons.push("active-grant-required");
        }
        reasons
    }
}
