//! Read-only diagnosis over recorded observations. A candidate still needs
//! snapshot verification at export time. This path never unlocks the vault.
use super::{Decision, Store};
use crate::{
    Error, Result, collector,
    model::{Harness, project_scope},
    registry,
    review::MergeIntent,
    vault::BodyRef,
};
use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Diagnosis {
    pub memory_id: String,
    pub version: u64,
    pub status: &'static str,
    pub reasons: Vec<&'static str>,
    pub duplicate_ids: Vec<String>,
}

impl<K> Store<'_, K> {
    /// For projection previews the caller already holds registry and capture locks.
    pub(crate) fn check_preview(&self, scope: &str, id: &str) -> Result<()> {
        let selected = HashSet::from([id]);
        let rows = diagnosis_filtered(&self.db, scope, Some(&selected))?;
        match rows.as_slice() {
            [row] if row.reasons.is_empty() => Ok(()),
            _ => Err(Error::ProjectionDenied),
        }
    }

    pub fn diagnose(&self, project: &str) -> Result<Vec<Diagnosis>> {
        let dir = state(&self.db)?;
        let _roots = registry::read_lock(dir)?;
        let _capture = collector::lock(dir)?;
        let tx = self.db.unchecked_transaction()?;
        let result = diagnosis(&tx, &project_scope(project))?;
        tx.commit()?;
        Ok(result)
    }
}

pub(super) fn state(db: &Connection) -> Result<&Path> {
    Path::new(db.path().ok_or(Error::InvalidInput)?)
        .parent()
        .ok_or(Error::InvalidInput)
}

#[derive(Default)]
struct Ingress {
    pending: HashSet<String>,
    restricted: HashSet<String>,
}

impl Ingress {
    // One read snapshot of the same sidecar consulted by require_drained.
    // A malformed or inaccessible queue must not look like an empty queue.
    fn read(db: &Connection, include_pending: bool) -> Result<Self> {
        let mut flags = Self::default();
        let path = Path::new(db.path().ok_or(Error::InvalidInput)?);
        let queue = path.with_file_name("ingress.sqlite3");
        if path.ends_with("memory.sqlite3") && queue.try_exists()? {
            let conn = Connection::open_with_flags(queue, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let tx = conn.unchecked_transaction()?;
            if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 1 {
                return Err(Error::DatabaseIncompatible);
            }
            let mut stmt = tx.prepare(
                "SELECT source_id,0 FROM outbox WHERE ?1 AND acknowledged=0
                 UNION ALL SELECT source_id,1 FROM sealed_sources",
            )?;
            let mut rows = stmt.query([include_pending])?;
            while let Some(row) = rows.next()? {
                if row.get::<_, bool>(1)? {
                    flags.restricted.insert(row.get(0)?);
                } else {
                    flags.pending.insert(row.get(0)?);
                }
            }
        }
        Ok(flags)
    }
}

pub(super) fn restricted_sources(db: &Connection) -> Result<HashSet<String>> {
    Ok(Ingress::read(db, false)?.restricted)
}

// Only a direct observation or selection of a specific observed branch
// identifies the origin of a revision. A projected copy is not its origin.
pub(super) fn origin<'a>(
    decisions: &'a [Decision],
    head: &BodyRef,
) -> Option<(&'a str, Option<&'a str>)> {
    decisions.iter().find_map(|d| match d {
        Decision::Track(o) if o.local.as_ref() == Some(head) => {
            Some((o.source_id.as_str(), Some(o.root_id.as_str())))
        }
        Decision::Resolve(r) if r.revision() == Some(head) => {
            r.selected_source().map(|s| (s, None))
        }
        _ => None,
    })
}

#[derive(Default)]
struct Endpoints {
    roots: HashMap<String, String>,
    reasons: BTreeSet<&'static str>,
}

fn endpoints(
    db: &Connection,
    scope: &str,
    selected: Option<&str>,
) -> Result<HashMap<String, Endpoints>> {
    let registry = registry::list(state(db)?)?;
    let mut paths = HashMap::new();
    for root in &registry.roots {
        *paths.entry(root.path()).or_insert(0) += 1;
    }
    let roots: HashMap<_, _> = registry
        .roots
        .iter()
        // A shared.md can also be recognized as a DSH topic. A second
        // registration must not grant export through that alternate route.
        .filter(|r| project_scope(r.project()) == scope && paths[r.path()] == 1)
        .map(|r| (r.id(), r.harness()))
        .collect();
    let ingress = Ingress::read(db, true)?;
    // A nullable OR here forces a scan of unrelated bindings on every
    // observation. Keep all bindings of each selected memory in scope.
    let filter = if selected.is_some() {
        "AND b.memory_id IN (SELECT value FROM json_each(?2))"
    } else {
        ""
    };
    // A canceled first preview leaves a binding, not a lost input. Only trust
    // its original empty bind or a confirmed removal by undo at the current
    // binding position. A later scan recording a deletion has a different event.
    let mut stmt = db.prepare(&format!(
        "SELECT b.memory_id, b.source_id, b.root_id, b.last_action,
                json_extract(b.last_body,'$.ciphertext_hash') IS NOT NULL, b.last_body IS NULL,
                CASE WHEN b.last_action='missing' AND b.parent_id IS NOT NULL
                     AND b.binding_id=b.source_id AND b.relative_path='shared.md'
                     AND b.last_body IS NULL AND b.baseline IS NULL THEN EXISTS (
                  SELECT 1 FROM events e WHERE e.position=b.position
                    AND e.memory_id=b.memory_id AND e.scope=r.scope
                    AND json_extract(e.payload,'$[0].kind')='projection' AND (
                      (json_extract(e.payload,'$[0].phase')='bound'
                       AND json_type(e.payload,'$[0].initial')='null'
                       AND json_extract(e.payload,'$[0].endpoint.binding_id')=b.binding_id
                       AND json_extract(e.payload,'$[0].endpoint.root_id')=b.root_id
                       AND json_extract(e.payload,'$[0].endpoint.parent_id')=b.parent_id)
                      OR (json_extract(e.payload,'$[0].phase')='projection_observed'
                          AND EXISTS (
                            SELECT 1 FROM plans p JOIN operations o USING(plan_id)
                            WHERE p.plan_id=json_extract(e.payload,'$[0].plan_id')
                              AND p.binding_id=b.binding_id AND p.memory_id=b.memory_id
                              AND p.root_id=b.root_id AND p.parent_id=b.parent_id
                              AND o.position=b.position AND e.causation_id=o.operation_id
                              AND p.status='confirmed' AND o.status='confirmed'
                              AND p.expected_ref='null' AND o.expected_ref='null'))
                    )
                ) ELSE 0 END
         FROM bindings b JOIN revisions r ON r.memory_id=b.memory_id AND r.version=1
         WHERE r.scope=?1 {filter}",
    ))?;
    let mut rows = match selected {
        Some(ids) => stmt.query([scope, ids])?,
        None => stmt.query([scope])?,
    };
    let mut groups = HashMap::<String, Endpoints>::new();
    while let Some(row) = rows.next()? {
        let group = groups.entry(row.get(0)?).or_default();
        let action: Option<String> = row.get(3)?;
        let root: Option<String> = row.get(2)?;
        let claude = root.as_deref().and_then(|id| roots.get(id)) == Some(&Harness::Claude);
        match action.as_deref() {
            Some("missing") if !claude || !row.get::<_, bool>(6)? => {
                group.reasons.insert("missing");
            }
            Some("unreadable") => {
                group.reasons.insert("unreadable");
            }
            Some("review") => {
                group.reasons.insert("review");
            }
            // Resolving a rejected projection can close the conflict without
            // establishing readable bytes at the missing or invalid target.
            Some("rejected") if row.get::<_, bool>(5)? => {
                group.reasons.insert("review");
            }
            _ => {}
        }
        let source: Option<String> = row.get(1)?;
        if row.get::<_, bool>(4)?
            || source
                .as_ref()
                .is_some_and(|s| ingress.restricted.contains(s))
        {
            group.reasons.insert("restricted");
        }
        if source.as_ref().is_some_and(|s| ingress.pending.contains(s)) {
            group.reasons.insert("pending-input");
        }
        match (source, root) {
            (Some(source), Some(root)) if roots.contains_key(root.as_str()) => {
                if roots[root.as_str()] == Harness::Codex {
                    group.reasons.insert("restricted");
                }
                group.roots.insert(source, root);
            }
            _ => {
                group.reasons.insert("unverified-source");
            }
        }
    }
    Ok(groups)
}

pub(super) fn diagnosis(db: &Connection, scope: &str) -> Result<Vec<Diagnosis>> {
    diagnosis_filtered(db, scope, None)
}

/// Caller holds registry and collector locks and a central read transaction.
/// Context checks only the requested IDs, skipping duplicate disclosure and
/// index text reads entirely.
pub(super) fn diagnosis_filtered(
    db: &Connection,
    scope: &str,
    selected: Option<&HashSet<&str>>,
) -> Result<Vec<Diagnosis>> {
    Ok(assessments(db, scope, selected, selected.is_none())?
        .into_iter()
        .map(|a| a.report)
        .collect())
}

/// Private inputs to the endpoint policy. Keep binding failures distinct from
/// the absence of a direct origin. A merge may explain only the latter.
pub(super) struct Assessment {
    pub report: Diagnosis,
    pub roots: HashMap<String, String>,
    pub invalid_binding: bool,
    pub origin_source: Option<String>,
    pub body: BodyRef,
    pub merge: Option<Box<MergeIntent>>,
}

pub(super) fn assessments(
    db: &Connection,
    scope: &str,
    selected: Option<&HashSet<&str>>,
    duplicates: bool,
) -> Result<Vec<Assessment>> {
    let selection = selected.map(serde_json::to_string).transpose()?;
    let mut bindings = endpoints(db, scope, selection.as_deref())?;
    // Keep the ID predicate separate from the all-project query. A nullable
    // OR would prevent SQLite from seeking directly to selected revisions.
    let filter = if selected.is_some() {
        "AND r.memory_id IN (SELECT value FROM json_each(?2))"
    } else {
        ""
    };
    let mut stmt = db.prepare(&format!(
        "SELECT r.memory_id,r.version,r.body,e.payload,
          EXISTS(SELECT 1 FROM conflicts WHERE memory_id=r.memory_id AND status='open'),
          EXISTS(SELECT 1 FROM plans p JOIN operations o USING(plan_id)
                 WHERE p.memory_id=r.memory_id AND o.status='prepared'),
          CASE WHEN ?3 THEN e.index_text END
         FROM revisions r JOIN events e ON r.position=e.position
           AND r.memory_id=e.memory_id AND r.scope=e.scope AND r.version=e.version
         WHERE r.scope=?1 {filter}
         AND r.version=(SELECT MAX(version) FROM revisions WHERE memory_id=r.memory_id)
         ORDER BY r.memory_id",
    ))?;
    let mut rows = stmt.query(params![scope, selection, duplicates])?;
    let mut results = Vec::new();
    let mut peers = HashMap::<_, Vec<usize>>::new();
    while let Some(row) = rows.next()? {
        let memory_id: String = row.get(0)?;
        let head: BodyRef = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let decisions: Vec<Decision> = serde_json::from_str(&row.get::<_, String>(3)?)?;
        let Endpoints { roots, mut reasons } = bindings.remove(&memory_id).unwrap_or_default();
        if row.get::<_, bool>(4)? {
            reasons.insert("open-conflict");
        }
        if row.get::<_, bool>(5)? {
            reasons.insert("prepared");
        }
        if head.indexable().is_none() {
            reasons.insert("restricted");
        }
        let invalid_binding = reasons.contains("unverified-source");
        let verified = origin(&decisions, &head).and_then(|(source, expected)| {
            roots
                .get(source)
                .filter(|id| expected.is_none_or(|r| r == id.as_str()))
                .map(|root| (source, root))
        });
        if let Some((_, root)) = verified {
            if duplicates && reasons.is_empty() {
                // BodyRef.plaintext_hash covers the whole envelope, including
                // source identity. Hash the verified original UTF-8 bytes
                // kept for FTS rebuilds instead, preserving CRLF exactly.
                let bytes = row
                    .get_ref(6)?
                    .as_str()
                    .map_err(|_| Error::DatabaseIncompatible)?
                    .as_bytes();
                let digest = Sha256::digest(bytes);
                peers
                    .entry((root.clone(), digest))
                    .or_default()
                    .push(results.len());
            }
        } else {
            reasons.insert("unverified-source");
        }
        let report = Diagnosis {
            memory_id,
            version: row.get(1)?,
            status: if reasons.is_empty() {
                "candidate"
            } else {
                "unresolved"
            },
            reasons: reasons.into_iter().collect(),
            duplicate_ids: Vec::new(),
        };
        let merge = match decisions.as_slice() {
            [Decision::MergeApplied(plan), Decision::Revise { body }]
                if *body == head && plan.output == head =>
            {
                Some(plan.clone())
            }
            _ => None,
        };
        results.push(Assessment {
            report,
            origin_source: verified.map(|(source, _)| source.to_owned()),
            roots,
            invalid_binding,
            body: head,
            merge,
        });
    }
    for group in peers.values().filter(|ids| ids.len() > 1) {
        for &i in group {
            results[i].report.duplicate_ids = group
                .iter()
                .filter(|&&j| j != i)
                .map(|&j| results[j].report.memory_id.clone())
                .collect();
        }
    }
    Ok(results)
}
