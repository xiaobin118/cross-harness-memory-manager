//! Optional, read-only sidebar summary. Never decrypt a snapshot or run a
//! per-project search. An uncertain project must remain accessible.
use super::{Store, recall::existing_lock};
use crate::{
    Error, Result, collector,
    keys::SystemKeys,
    model::{RegisteredRoot, project_scope},
    registry,
    vault::Vault,
};
use std::{collections::BTreeMap, path::Path};

pub fn empty_projects(state: &Path, roots: &[RegisteredRoot]) -> Result<Vec<String>> {
    if roots.is_empty() {
        return Ok(vec![]);
    }
    let state = dunce::canonicalize(state)?;
    let registry_lock = existing_lock(&state, "roots.lock")?;
    registry_lock
        .try_lock_shared()
        .map_err(|_| Error::Unstable)?;
    if !registry::list(&state)?
        .roots
        .iter()
        .map(|r| r.id())
        .eq(roots.iter().map(|r| r.id()))
        || roots.iter().any(|r| state.starts_with(r.path()))
    {
        return Err(Error::Unstable);
    }
    let capture = existing_lock(&state, "ingress.lock")?;
    capture.try_lock_shared().map_err(|_| Error::Unstable)?;
    let health = collector::read_health(&state)?;
    let mut candidates = BTreeMap::new();
    for root in roots {
        let clean = health.get(root.id()).is_some_and(|h| h.clean());
        let entry = candidates.entry(root.project()).or_insert(true);
        *entry &= clean;
    }
    let mut empty: BTreeMap<_, _> = candidates
        .into_iter()
        .filter(|(_, clean)| *clean)
        .map(|(name, _)| (project_scope(name), name.to_owned()))
        .collect();
    if empty.is_empty() {
        return Ok(vec![]);
    }

    let vault = Vault::unconfigured(state.join("vault"), SystemKeys);
    let store = Store::open_for_cards(&state.join("memory.sqlite3"), &vault)?;
    // Check only current revisions. NULL denotes restricted or unavailable
    // content, never an empty document. Preserve outstanding review work.
    let mut stmt = store.db.prepare(
        "SELECT DISTINCT r.scope FROM revisions r
         LEFT JOIN events e ON e.position=r.position AND e.memory_id=r.memory_id
             AND e.version=r.version AND e.scope=r.scope
         WHERE r.version=(SELECT MAX(version) FROM revisions WHERE memory_id=r.memory_id)
           AND (e.index_text IS NULL
             OR trim(e.index_text, char(9,10,11,12,13,32,160,12288,65279)) <> ''
             OR EXISTS(SELECT 1 FROM conflicts c WHERE c.memory_id=r.memory_id AND c.status='open')
             OR EXISTS(SELECT 1 FROM plans p JOIN operations o USING(plan_id)
                       WHERE p.memory_id=r.memory_id AND o.status='prepared'))",
    )?;
    for scope in stmt.query_map([], |row| row.get::<_, String>(0))? {
        empty.remove(&scope?);
    }
    Ok(empty.into_values().collect())
}
