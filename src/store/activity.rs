//! Optional bounded local reports. No writes to the event log, load evidence,
//! feedback rankings or routing configuration. Never unlock or export a body.
use super::{
    Store,
    recall::{Routes, existing_lock},
};
use crate::domain::activity::Scope;
pub use crate::domain::activity::{Assessment, Capture};
use crate::{
    Error, Result,
    keys::SystemKeys,
    model::{RegisteredRoot, project_scope},
    reconcile::new_id,
    registry,
    vault::Vault,
};
use rusqlite::{OpenFlags, Transaction, TransactionBehavior, params};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
pub struct Task {
    task_id: String,
    recorded_at: i64,
    request_observed: bool,
    #[serde(flatten)]
    capture: Capture,
    assessment: Option<Assessment>,
}

// Optional metadata is allocated on first opt-in only. Neither a hook nor
// the history viewer should initialize, migrate or repair a missing store.
fn access<T>(
    state: &Path,
    write: bool,
    action: impl FnOnce(&Transaction<'_>, &[RegisteredRoot]) -> Result<T>,
) -> Result<T> {
    if !crate::model::check_components(state)? {
        return Err(Error::RootUnavailable);
    }
    let state = dunce::canonicalize(state)?;
    let registry_lock = existing_lock(&state, "roots.lock")?;
    registry_lock
        .try_lock_shared()
        .map_err(|_| Error::Unstable)?;
    let roots = registry::list(&state)?.roots;
    if roots.iter().any(|r| state.starts_with(r.path())) {
        return Err(Error::InvalidInput);
    }
    let ingress = existing_lock(&state, "ingress.lock")?;
    ingress.try_lock_shared().map_err(|_| Error::Unstable)?;
    let vault = Vault::unconfigured(state.join("vault"), SystemKeys);
    let (flags, behavior) = if write {
        (
            OpenFlags::SQLITE_OPEN_READ_WRITE,
            TransactionBehavior::Immediate,
        )
    } else {
        (
            OpenFlags::SQLITE_OPEN_READ_ONLY,
            TransactionBehavior::Deferred,
        )
    };
    let mut store = Store::open_existing(&state.join("memory.sqlite3"), &vault, flags)?;
    let tx = store.db.transaction_with_behavior(behavior)?;
    let result = action(&tx, &roots)?;
    tx.commit()?;
    Ok(result)
}

fn exists(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='task_activity')",
        [],
        |r| r.get(0),
    )?)
}

fn verify(
    tx: &Transaction<'_>,
    roots: &[RegisteredRoot],
    routes: &Routes,
    project: &str,
    capture: &Capture,
) -> Result<()> {
    if !roots.iter().any(|r| r.project() == project) {
        return Err(Error::ScopeMismatch);
    }
    for item in &capture.items {
        let owner = match item.scope {
            Scope::Project => project,
            Scope::Global => routes
                .granted_owner(&item.memory_id, item.version)
                .or_else(|| {
                    if item.level == crate::domain::activity::Level::Hint {
                        routes.profile_owner(project, &item.memory_id, item.version)
                    } else {
                        None
                    }
                })
                .filter(|p| *p != project)
                .ok_or(Error::ScopeMismatch)?,
        };
        let scope = project_scope(owner);
        let ids = std::collections::HashSet::from([item.memory_id.as_str()]);
        let reports = super::diagnose::diagnosis_filtered(tx, &scope, Some(&ids))?;
        if !matches!(reports.as_slice(), [r] if r.version == item.version && r.reasons.is_empty()) {
            return Err(Error::StaleVersion);
        }
        let root: Option<String> = tx
            .query_row(
                "SELECT b.root_id FROM bindings b JOIN revisions r USING(memory_id)
             JOIN events e ON e.position=r.position
             WHERE b.memory_id=?1 AND b.source_id=?2 AND r.version=?3 AND r.scope=?4
             AND e.index_text IS NOT NULL",
                params![item.memory_id, item.source_id, item.version, scope],
                |row| row.get(0),
            )
            .map_err(|_| Error::ScopeMismatch)?;
        if !roots.iter().any(|r| {
            r.project() == owner && r.harness() == item.harness && Some(r.id()) == root.as_deref()
        }) {
            return Err(Error::ScopeMismatch);
        }
    }
    Ok(())
}

pub fn record(state: &Path, cwd: &Path, capture: Capture) -> Result<Task> {
    capture.validate()?;
    access(state, true, |tx, roots| {
        let routes = Routes::load(state)?;
        let project = routes.resolve(cwd).map_err(|_| Error::ScopeMismatch)?;
        verify(tx, roots, &routes, project, &capture)?;
        let scope = project_scope(project);
        tx.execute_batch("CREATE TABLE IF NOT EXISTS task_activity (
            task_id TEXT PRIMARY KEY, scope TEXT NOT NULL, recorded_at INTEGER NOT NULL DEFAULT(unixepoch()),
            capture TEXT NOT NULL, assessment TEXT, request_observed INTEGER NOT NULL DEFAULT 0
        ) STRICT;
        CREATE INDEX IF NOT EXISTS activity_scope ON task_activity(scope,recorded_at);
        DELETE FROM task_activity WHERE recorded_at<=unixepoch('now','-30 days');")?;
        let task_id = new_id()?;
        let recorded_at = tx.query_row(
            "INSERT INTO task_activity(task_id,scope,capture) VALUES(?1,?2,?3) RETURNING recorded_at",
            params![task_id, scope, serde_json::to_string(&capture)?],
            |row| row.get(0),
        )?;
        tx.execute(
            "DELETE FROM task_activity WHERE rowid IN (
             SELECT rowid FROM task_activity WHERE scope=?1
             ORDER BY recorded_at DESC,rowid DESC LIMIT -1 OFFSET 256)",
            [scope],
        )?;
        if routes != Routes::load(state)? || routes.resolve(cwd) != Ok(project) {
            return Err(Error::PolicyChanged);
        }
        Ok(Task {
            task_id,
            recorded_at,
            capture,
            assessment: None,
            request_observed: false,
        })
    })
}

fn read(tx: &Transaction<'_>, project: &str, id: Option<&str>) -> Result<Vec<Task>> {
    if project.trim().is_empty() {
        return Err(Error::InvalidInput);
    }
    if !exists(tx)? {
        return Ok(vec![]);
    }
    let mut stmt = tx.prepare(
        "SELECT task_id,recorded_at,capture,assessment,request_observed FROM task_activity
        WHERE scope=?1 AND recorded_at>unixepoch('now','-30 days') AND (?2 IS NULL OR task_id=?2)
        ORDER BY recorded_at DESC,rowid DESC LIMIT 256",
    )?;
    let mut rows = stmt.query(params![project_scope(project), id])?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let capture: Capture = serde_json::from_str(&row.get::<_, String>(2)?)?;
        let assessment: Option<Assessment> = row
            .get::<_, Option<String>>(3)?
            .as_deref()
            .map(serde_json::from_str)
            .transpose()?;
        capture.validate()?;
        if let Some(a) = &assessment {
            a.validate(&capture)?
        }
        result.push(Task {
            task_id: row.get(0)?,
            recorded_at: row.get(1)?,
            request_observed: row.get(4)?,
            capture,
            assessment,
        });
    }
    Ok(result)
}

pub fn list(state: &Path, project: &str) -> Result<Vec<Task>> {
    access(state, false, |tx, _| read(tx, project, None))
}

/// An observer may confirm receipt before the task has a final result.
/// Compare the complete ordered delivery and the caller, even for retries.
pub fn observe(state: &Path, project: &str, id: &str, seen: Capture) -> Result<Task> {
    seen.validate()?;
    access(state, true, |tx, _| {
        let mut task = read(tx, project, Some(id))?.pop().ok_or(Error::Missing)?;
        if seen.items.is_empty() || task.capture != seen {
            return Err(Error::ScopeMismatch);
        }
        tx.execute(
            "UPDATE task_activity SET request_observed=1 WHERE task_id=?1 AND scope=?2",
            params![id, project_scope(project)],
        )?;
        task.request_observed = true;
        Ok(task)
    })
}

pub fn assess(state: &Path, project: &str, id: &str, assessment: Assessment) -> Result<Task> {
    access(state, true, |tx, _| {
        let mut task = read(tx, project, Some(id))?.pop().ok_or(Error::Missing)?;
        assessment.validate(&task.capture)?;
        if let Some(previous) = &task.assessment {
            return if previous == &assessment {
                Ok(task)
            } else {
                Err(Error::EventIdConflict)
            };
        }
        tx.execute(
            "UPDATE task_activity SET assessment=?1 WHERE task_id=?2 AND scope=?3",
            params![
                serde_json::to_string(&assessment)?,
                id,
                project_scope(project)
            ],
        )?;
        task.assessment = Some(assessment);
        Ok(task)
    })
}

pub fn forget(state: &Path, project: &str, id: &str) -> Result<usize> {
    access(state, true, |tx, _| {
        if !exists(tx)? {
            return Ok(0);
        }
        Ok(tx.execute(
            "DELETE FROM task_activity WHERE scope=?1 AND task_id=?2",
            params![project_scope(project), id],
        )?)
    })
}
