//! Owner-side schema v1. Normalize a revision once, retaining every binding.
//! The view has no path, plaintext, snapshot reference, ticket or review token.
use super::{Routes, Store, existing_lock};
use crate::{
    Error, Result, adapter, collector,
    model::{Harness, ResourceRole, project_scope},
    registry,
    store::diagnose,
};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize)]
pub struct CatalogEntry {
    memory_id: String,
    version: u64,
    sources: Vec<Source>,
    native_type: Option<&'static str>,
    kind: Option<String>,
    evidence: Option<String>,
    blockers: Vec<&'static str>,
    globally_shared: bool,
    hint_targets: Vec<String>,
}

#[derive(Serialize)]
struct Source {
    source_id: String,
    harness: Harness,
    role: Option<ResourceRole>,
    origin: bool,
    clean: bool,
}

impl<K> Store<'_, K> {
    pub fn catalog(&self, project: &str) -> Result<Vec<CatalogEntry>> {
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        let state = diagnose::state(&self.db)?;
        let registry = existing_lock(state, "roots.lock")?;
        registry.lock_shared()?;
        let ingress = existing_lock(state, "ingress.lock")?;
        ingress.lock_shared()?;
        let (routes, _) = Routes::for_edit(state, project)?;
        let roots = registry::list(state)?.roots;
        let health = collector::read_health(state)?;
        let mut roles = HashMap::new();
        let mut owners = HashMap::new();
        for root in roots.iter().filter(|r| r.project() == project) {
            owners.insert(root.id(), root.harness());
            if let Ok(entries) = adapter::discover(root) {
                for d in entries {
                    roles.insert(
                        d.source_id().as_str().to_owned(),
                        adapter::classify(root, d.path()),
                    );
                }
            }
        }
        let tx = self.db.unchecked_transaction()?;
        let mut records = Vec::new();
        for a in diagnose::assessments(&tx, &project_scope(project), None, false)? {
            let mut sources = vec![];
            for (source_id, root) in a.roots {
                let Some(&harness) = owners.get(root.as_str()) else {
                    continue;
                };
                sources.push(Source {
                    role: roles.remove(&source_id).flatten(),
                    origin: a.origin_source.as_ref() == Some(&source_id),
                    clean: health.get(&root).is_some_and(|h| h.clean()),
                    source_id,
                    harness,
                });
            }
            sources.sort_by(|a, b| a.source_id.cmp(&b.source_id));
            let memory_id = a.report.memory_id;
            let version = a.report.version;
            // Only examine an ordinary indexed Claude header, never open the vault.
            let native_type = if a.report.reasons.is_empty()
                && sources
                    .iter()
                    .any(|s| s.origin && s.role == Some(ResourceRole::ClaudeTopic))
            {
                let header:Option<String>=tx.query_row(
                    "SELECT substr(e.index_text,1,4096) FROM revisions r JOIN events e USING(position)
                     WHERE r.memory_id=?1 AND r.version=?2",rusqlite::params![memory_id,version],|r|r.get(0))?;
                header.as_deref().and_then(adapter::claude_memory_type)
            } else {
                None
            };
            let card = routes
                .codex_cards
                .iter()
                .find(|c| c.project == project && c.memory_id == memory_id && c.version == version);
            let globally_shared = routes.granted_owner(&memory_id, version) == Some(project);
            let hint_targets = routes
                .profile_grants
                .iter()
                .filter(|g| card.is_some_and(|c| g.matches(c, &g.target)))
                .map(|g| g.target.clone())
                .collect();
            records.push(CatalogEntry {
                memory_id,
                version,
                sources,
                native_type,
                kind: card.map(|c| c.kind.clone()),
                evidence: card.map(|c| c.evidence.clone()),
                blockers: a.report.reasons,
                globally_shared,
                hint_targets,
            });
        }
        tx.commit()?;
        Ok(records)
    }
}
