//! Explicit selection of verified, ordinary revisions. A report is valid at
//! the final read transaction. It does not predict unobserved source edits.
use super::{Diagnosis, Store, diagnose::diagnosis_filtered};
use crate::{
    Error, Result, adapter, collector,
    keys::KeyProvider,
    model::{Harness, RegisteredRoot, ResourceRole, SourceId, project_scope},
    registry,
    vault::{self, BodyRef},
};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
pub struct ContextPack {
    pub items: Vec<ContextItem>,
    pub warnings: Vec<ContextWarning>,
    /// Preserve the original interleaving for renderers with a shared budget.
    #[serde(skip)]
    pub order: Vec<String>,
}

#[derive(Serialize)]
pub struct ContextItem {
    #[serde(skip)]
    pub(super) binding_snapshot: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub capture_warnings: Vec<&'static str>,
    pub memory_id: String,
    pub version: u64,
    pub source_id: SourceId,
    pub harness: Harness,
    pub rule_version: u32,
    pub observed_at: i64,
    pub status: &'static str,
    pub body: String,
}

#[derive(Serialize)]
pub struct ContextWarning {
    pub memory_id: String,
    pub version: u64,
    pub reasons: Vec<&'static str>,
}

#[derive(PartialEq, Serialize)]
struct Binding {
    source: Option<String>,
    root: Option<String>,
    position: u64,
}

#[derive(PartialEq)]
struct Selection {
    diagnosis: Diagnosis,
    body: BodyRef,
    observed_at: i64,
    bindings: Vec<Binding>,
    capture_warnings: Vec<&'static str>,
}

/// Optional preconditions are positional, matching the caller's ID order.
/// Omitting them preserves the interactive latest-revision behavior.
#[derive(Default)]
pub struct ContextPolicy<'a> {
    pub versions: &'a [u64],
    pub bindings: &'a [(String, u64)],
    pub require_clean: bool,
}

/// Resolve all IDs under the project before opening even one blob. Pin the
/// bindings too: an observation can invalidate a choice without a new version.
fn select(db: &Connection, scope: &str, order: &[String]) -> Result<Vec<Selection>> {
    let tx = db.unchecked_transaction()?;
    let health = collector::read_health(super::diagnose::state(db)?)?;
    let requested = order.iter().map(String::as_str).collect();
    let mut reports: HashMap<_, _> = diagnosis_filtered(&tx, scope, Some(&requested))?
        .into_iter()
        .map(|d| (d.memory_id.clone(), d))
        .collect();
    if reports.len() != order.len() {
        return Err(Error::Missing);
    }
    let mut result = Vec::with_capacity(order.len());
    let mut revision = tx.prepare(
        "SELECT r.body,e.observed_at FROM revisions r JOIN events e USING(position)
         WHERE r.scope=?1 AND r.memory_id=?2 AND r.version=?3",
    )?;
    // There is no bindings index on memory_id. Read the selected watermarks
    // together so that a long selection still takes just one table scan.
    let mut bindings = tx.prepare(
        "SELECT memory_id,source_id,root_id,position FROM bindings
         WHERE memory_id IN (SELECT value FROM json_each(?1))
         ORDER BY memory_id,binding_id",
    )?;
    let mut pins = HashMap::<String, Vec<Binding>>::new();
    let mut rows = bindings.query([serde_json::to_string(order)?])?;
    while let Some(row) = rows.next()? {
        pins.entry(row.get(0)?).or_default().push(Binding {
            source: row.get(1)?,
            root: row.get(2)?,
            position: row.get(3)?,
        });
    }
    for id in order {
        let diagnosis = reports.remove(id).ok_or(Error::Missing)?;
        let (encoded, observed_at): (String, i64) = revision
            .query_row(params![scope, id, diagnosis.version], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let bindings = pins.remove(id).unwrap_or_default();
        let mut warnings = std::collections::BTreeSet::new();
        if bindings.is_empty() {
            warnings.insert("capture-unscanned");
        }
        for binding in &bindings {
            let Some(h) = binding.root.as_ref().and_then(|r| health.get(r)) else {
                warnings.insert("capture-unscanned");
                continue;
            };
            if !h.scanned {
                warnings.insert("capture-unscanned");
            }
            if h.dirty {
                warnings.insert("capture-dirty");
            }
            if h.gap {
                warnings.insert("capture-gap");
            }
            if h.pending != 0 {
                warnings.insert("capture-pending");
            }
        }
        result.push(Selection {
            diagnosis,
            body: serde_json::from_str(&encoded)?,
            observed_at,
            bindings,
            capture_warnings: warnings.into_iter().collect(),
        });
    }
    Ok(result)
}

impl<K: KeyProvider> Store<'_, K> {
    pub fn context(&self, project: &str, ids: &[String]) -> Result<ContextPack> {
        self.context_with_policy(project, ids, ContextPolicy::default())
    }

    pub fn context_with_policy(
        &self,
        project: &str,
        ids: &[String],
        policy: ContextPolicy<'_>,
    ) -> Result<ContextPack> {
        self.context_checked(project, ids, policy, || {})
    }

    fn context_checked(
        &self,
        project: &str,
        ids: &[String],
        policy: ContextPolicy<'_>,
        before_recheck: impl FnOnce(),
    ) -> Result<ContextPack> {
        let state = super::diagnose::state(&self.db)?;
        let _registry = registry::read_lock(state)?;
        let _capture = collector::lock(state)?;
        self.context_locked(project, ids, policy, before_recheck)
    }

    /// Recall keeps the same locks across search, project and global reads.
    pub(super) fn context_locked(
        &self,
        project: &str,
        ids: &[String],
        policy: ContextPolicy<'_>,
        before_recheck: impl FnOnce(),
    ) -> Result<ContextPack> {
        if project.trim().is_empty() || ids.is_empty() || ids.iter().any(|id| id.trim().is_empty())
        {
            return Err(Error::InvalidInput);
        }
        let mut unique = HashSet::new();
        let order: Vec<_> = ids
            .iter()
            .filter(|id| unique.insert(id.as_str()))
            .cloned()
            .collect();
        if (!policy.versions.is_empty()
            && (policy.versions.len() != ids.len()
                || order.len() != ids.len()
                || policy.versions.contains(&0)))
            || (!policy.bindings.is_empty()
                && (policy.bindings.len() != ids.len() || policy.versions.is_empty()))
        {
            return Err(Error::InvalidInput);
        }
        let state = super::diagnose::state(&self.db)?;
        let scope = project_scope(project);
        let roots = registry::list(state)?.roots;
        let selected = select(&self.db, &scope, &order)?;
        // Check the whole request before opening any blobs or applying budgets.
        for (i, entry) in selected.iter().enumerate() {
            if policy
                .versions
                .get(i)
                .is_some_and(|v| *v != entry.diagnosis.version)
                || policy.bindings.get(i).is_some_and(|(source, pos)| {
                    !entry
                        .bindings
                        .iter()
                        .any(|b| b.source.as_ref() == Some(source) && b.position == *pos)
                })
            {
                return Err(Error::StaleVersion);
            }
            if policy.require_clean && !entry.capture_warnings.is_empty() {
                return Err(Error::CaptureNotClean);
            }
        }
        let mut pack = ContextPack {
            items: Vec::new(),
            warnings: Vec::new(),
            order,
        };
        for entry in &selected {
            let d = &entry.diagnosis;
            let reasons = if !d.reasons.is_empty() {
                d.reasons.clone()
            } else if entry.body.indexable().is_none() {
                vec!["restricted"]
            } else {
                let input = self.vault.snapshot(&entry.body)?;
                if vault::requires_sealing(&input) {
                    vec!["restricted"]
                } else if !entry.verified(&input, &roots, project, &scope) {
                    vec!["unverified-source"]
                } else {
                    pack.items.push(ContextItem {
                        // Restoring a backup can reuse a binding position and
                        // version for a different snapshot on a second branch.
                        binding_snapshot: crate::model::identity((&entry.bindings, &entry.body))?,
                        capture_warnings: entry.capture_warnings.clone(),
                        memory_id: d.memory_id.clone(),
                        version: d.version,
                        source_id: input.source_id,
                        harness: input.evidence.harness,
                        rule_version: input.evidence.rule_version,
                        observed_at: entry.observed_at,
                        status: d.status,
                        body: String::from_utf8(input.bytes).map_err(|_| Error::InvalidInput)?,
                    });
                    continue;
                }
            };
            pack.warnings.push(ContextWarning {
                memory_id: d.memory_id.clone(),
                version: d.version,
                reasons,
            });
        }
        before_recheck();
        match select(&self.db, &scope, &pack.order) {
            Ok(now) if now == selected => Ok(pack),
            Ok(_) | Err(Error::Missing) => Err(Error::StaleVersion),
            Err(e) => Err(e),
        }
    }
}

impl Selection {
    fn verified(
        &self,
        input: &crate::model::SnapshotInput,
        roots: &[RegisteredRoot],
        project: &str,
        scope: &str,
    ) -> bool {
        let e = &input.evidence;
        e.scope.as_deref() == Some(scope)
            && matches!(e.role, ResourceRole::DshTopic | ResourceRole::ClaudeShared)
            && e.relative_path.components().count() == 1
            && adapter::resource_role(e.harness, &e.relative_path) == Some(e.role)
            && e.rule_version == adapter::RULE_VERSION
            && roots
                .iter()
                .any(|r| r.project() == project && r.id() == e.root_id && r.harness() == e.harness)
            && self.bindings.iter().any(|b| {
                b.source.as_deref() == Some(input.source_id.as_str())
                    && b.root.as_deref() == Some(&e.root_id)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        reconcile::{open_vault, scan},
        store::{Decision, DecisionBatch},
    };
    use std::fs;

    // The callback is a deterministic barrier after loading, before recheck.
    // A second connection commits directly while the collector is idle.
    #[test]
    fn changed_head_requires_retry() {
        for change in ["head", "binding", "conflict"] {
            let dir =
                tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir()).unwrap()).unwrap();
            let state = dir.path().join("state");
            let path = dir.path().join("dsh");
            fs::create_dir(&path).unwrap();
            let root = registry::add(
                &state,
                RegisteredRoot::new(Harness::Dsh, "p", &path).unwrap(),
            )
            .unwrap();
            let file = path.join("topic.md");
            fs::write(&file, "A").unwrap();
            let vault = open_vault(&state).unwrap();
            let db = state.join("memory.sqlite3");
            let mut writer = Store::open(&db, &vault).unwrap();
            let reader = Store::open(&db, &vault).unwrap();
            let item = scan(&mut writer, &[root]).unwrap().remove(0);
            let id = item.memory_id;
            let a = writer.head(&id).unwrap().unwrap().body;
            let result = reader.context_checked(
                "p",
                std::slice::from_ref(&id),
                ContextPolicy::default(),
                || {
                    let decision = match change {
                        "head" => Decision::Revise { body: a },
                        "binding" => Decision::Observe {
                            source_id: item.source_id,
                            body: a,
                        },
                        _ => Decision::OpenConflict {
                            conflict_id: "test".into(),
                            base: a.clone(),
                            ours: a.clone(),
                            theirs: a,
                        },
                    };
                    writer
                        .commit(Some(1), DecisionBatch::new("race", &id, "p", decision))
                        .unwrap();
                },
            );
            assert!(matches!(result, Err(Error::StaleVersion)), "{change}");
        }
    }
}
