//! A reversible view of current, ordinary project memories. Never write usage
//! from search, context export, a scan or a hook, even when no results remain.
use super::{Endpoints, Kind, Store, TransactionBehavior, diagnose, history};
use crate::{Result, model::check_components, store::recall::Routes};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const DAY: i64 = 86_400;

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(in crate::store) struct Policy {
    pub(in crate::store) project: String,
    forget_after_days: Option<u8>,
    #[serde(default)]
    pinned: Vec<Pin>,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Pin {
    memory_id: String,
    version: u64,
}

impl Policy {
    pub(in crate::store) fn valid(&self) -> bool {
        let mut seen = HashSet::new();
        !self.project.trim().is_empty()
            && self.forget_after_days.is_none_or(|n| (1..=30).contains(&n))
            && self.pinned.iter().all(|p| {
                p.version > 0 && !p.memory_id.trim().is_empty() && seen.insert(&p.memory_id)
            })
    }
}

#[derive(Serialize)]
pub struct Curation {
    as_of: i64,
    feedback_ranking: bool,
    forget_after_days: Option<u8>,
    pub(in crate::store) items: Vec<Candidate>,
}

#[derive(Serialize)]
pub(in crate::store) struct Candidate {
    pub(in crate::store) memory_id: String,
    pub(in crate::store) version: u64,
    observed_at: i64,
    last_tool_read_at: Option<i64>,
    tool_sessions: usize,
    inactive_days: i64,
    pinned: bool,
    pub(in crate::store) dormant: bool,
    pub(in crate::store) importance: u8,
}

impl<K> Store<'_, K> {
    pub fn curate(&self, project: &str) -> Result<Curation> {
        let dir = diagnose::state(&self.db)?;
        let routes = if check_components(&dir.join("recall.json"))? {
            Some(Routes::load(dir)?)
        } else {
            None
        };
        let policy = routes
            .as_ref()
            .and_then(|r| r.curation.iter().find(|p| p.project == project));
        self.with_endpoints(
            project,
            TransactionBehavior::Deferred,
            None,
            |tx, scope, endpoints| report(tx, scope, endpoints, policy),
        )
    }

    pub(in crate::store) fn curate_locked(
        &self,
        project: &str,
        policy: &Policy,
        selected: Option<&HashSet<&str>>,
    ) -> Result<Curation> {
        self.with_endpoints_locked(
            project,
            TransactionBehavior::Deferred,
            selected,
            |tx, scope, endpoints| report(tx, scope, endpoints, Some(policy)),
        )
    }
}

#[derive(Default)]
struct Usage {
    sessions: HashSet<String>,
    last: Option<i64>,
}

fn report(
    tx: &Transaction<'_>,
    scope: &str,
    endpoints: Endpoints,
    rule: Option<&Policy>,
) -> Result<Curation> {
    let now: i64 = tx.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    let mut usage = HashMap::<String, Usage>::new();
    // Reuse the exact grant, binding, lineage and retention checks of load-status.
    for row in history::history(tx, scope, None, &endpoints)? {
        if row.current
            && row.agent_id.is_some()
            && row.recorded_at <= now
            && matches!(row.observation.kind, Kind::ToolRead)
        {
            let reads = usage.entry(row.observation.memory_id).or_default();
            reads.sessions.insert(row.session_ref);
            reads.last = Some(reads.last.unwrap_or_default().max(row.recorded_at));
        }
    }
    let heads: BTreeMap<_, _> = endpoints
        .items
        .iter()
        .filter(|e| e.export_blockers.is_empty())
        .map(|e| (&e.memory_id, e.version))
        .collect();
    let mut time = tx.prepare(
        "SELECT e.observed_at FROM revisions r JOIN events e USING(position)
         WHERE r.scope=?1 AND r.memory_id=?2 AND r.version=?3",
    )?;
    let window = rule.and_then(|p| p.forget_after_days);
    let mut items = Vec::with_capacity(heads.len());
    for (id, version) in heads {
        let observed_at: i64 = time.query_row((scope, id, version), |row| row.get(0))?;
        let reads = usage.remove(id).unwrap_or_default();
        let last = observed_at.max(reads.last.unwrap_or_default());
        let inactive_days = now.saturating_sub(last).max(0) / DAY;
        let pinned = rule.is_some_and(|p| {
            p.pinned
                .iter()
                .any(|pin| pin.memory_id == *id && pin.version == version)
        });
        let dormant = !pinned && window.is_some_and(|days| inactive_days >= i64::from(days));
        let tool_sessions = reads.sessions.len();
        // Bounded and local to one head. One Agent cannot grant itself a pin.
        let importance = if pinned {
            100
        } else {
            let recency = match inactive_days {
                0..=6 => 20,
                7..=29 => 10,
                _ => 0,
            };
            recency + 15 * tool_sessions.min(5) as u8
        };
        items.push(Candidate {
            memory_id: id.clone(),
            version,
            observed_at,
            last_tool_read_at: reads.last,
            tool_sessions,
            inactive_days,
            pinned,
            dormant,
            importance,
        });
    }
    Ok(Curation {
        as_of: now,
        feedback_ranking: rule.is_some(),
        forget_after_days: window,
        items,
    })
}
