//! Independent local outbox. Activity in the central store, including a
//! failed migration or an unavailable writer, cannot prevent capture.
mod health;
mod queue;
pub use health::{CaptureHealth, RootStatus, root_status};
pub(crate) use health::{read_health, stream_health};

use crate::{
    Error, Result,
    keys::KeyProvider,
    model::{RegisteredRoot, SourceId, project_scope},
    reconcile::{self, ScanItem},
    registry,
    store::{Decision, Store},
    vault::{BodyRef, Vault},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Sample {
    Present(BodyRef),
    Missing,
    Unreadable,
}

impl Sample {
    fn body(&self) -> Option<&BodyRef> {
        if let Self::Present(body) = self {
            Some(body)
        } else {
            None
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delivery {
    pub(crate) event_id: String,
    pub(crate) collector_id: String,
    pub(crate) seq: u64,
    pub(crate) root_id: String,
    pub(crate) source_id: SourceId,
    pub(crate) sample: Sample,
    pub(crate) echo_plan: Option<String>,
}

impl Delivery {
    pub(crate) fn body(&self) -> Option<&BodyRef> {
        self.sample.body()
    }
    pub(crate) fn decision(&self) -> Decision {
        Decision::Ingress(Box::new(self.clone()))
    }

    /// Detect a lost ACK before generating any new IDs, reading a key, or
    /// computing a decision against a head that may have advanced since.
    fn previous(&self, db: &Connection, root: &RegisteredRoot) -> Result<Option<ScanItem>> {
        let mut stmt =
            db.prepare("SELECT memory_id,version,scope,payload FROM events WHERE event_id=?1")?;
        let mut rows = stmt.query([&self.event_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let payload: Vec<Decision> = serde_json::from_str(&row.get::<_, String>(3)?)?;
        if row.get::<_, String>(2)? != project_scope(root.project())
            || !matches!(payload.last(),Some(Decision::Ingress(d)) if **d==*self)
        {
            return Err(Error::EventIdConflict);
        }
        Ok(Some(ScanItem {
            memory_id: row.get(0)?,
            version: row.get(1)?,
            source_id: self.source_id.clone(),
            action: "unchanged".into(),
        }))
    }
}

#[derive(Debug, Default, Serialize)]
pub struct CaptureReport {
    pub queued: usize,
    #[serde(skip)]
    seen: Vec<(SourceId, Sample)>,
}
#[derive(Debug, Default, Serialize)]
pub struct ReconcileReport {
    pub items: Vec<ScanItem>,
    pub gaps: Vec<String>,
    pub delivered: usize,
    pub retried: usize,
}
#[derive(Debug, Default, Serialize)]
pub struct RecoveryReport {
    pub items: Vec<ScanItem>,
    pub gaps: Vec<String>,
    pub delivered: usize,
    pub retried: usize,
    pub recovered_plans: Vec<String>,
    pub pending_plans: Vec<String>,
    pub conflicts: Vec<String>,
}

pub struct Collector<'a, K> {
    state: PathBuf,
    vault: &'a Vault<K>,
    roots: Vec<RegisteredRoot>,
    ingress: Connection,
}

pub(crate) fn lock(state: &Path) -> Result<File> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(state.join("ingress.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn sidecar(db: &Connection) -> Option<PathBuf> {
    let path = Path::new(db.path()?);
    (path.file_name()? == "memory.sqlite3").then(|| path.with_file_name("ingress.sqlite3"))
}

/// Write sensitivity labels before acknowledging a central decision. A
/// central rollback can only leave a stricter classification, never a leak.
/// Rebuild never invokes this path.
pub(crate) fn protect_sources(db: &Connection, memory: &str) -> Result<()> {
    let Some(path) = sidecar(db) else {
        return Ok(());
    };
    let mut stmt = db.prepare(
        "SELECT b.source_id FROM bindings b JOIN revisions r USING(memory_id)
         WHERE b.memory_id=?1 AND b.source_id IS NOT NULL
           AND r.version=(SELECT max(version) FROM revisions WHERE memory_id=?1)
           AND (json_extract(r.body,'$.ciphertext_hash') IS NOT NULL
             OR json_extract(b.last_body,'$.ciphertext_hash') IS NOT NULL)",
    )?;
    let ids = stmt
        .query_map([memory], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !ids.is_empty() {
        let mut db = queue::open(&path, &[])?;
        let tx = db.transaction()?;
        for id in ids {
            tx.execute("INSERT OR IGNORE INTO sealed_sources VALUES(?1)", [id])?;
        }
        tx.commit()?;
    }
    Ok(())
}

pub(crate) fn require_drained(db: &Connection, memory: &str) -> Result<()> {
    let Some(path) = sidecar(db) else {
        return Ok(());
    };
    if !path.try_exists()? {
        return Ok(());
    }
    let queue = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut ids =
        db.prepare("SELECT source_id FROM bindings WHERE memory_id=?1 AND source_id IS NOT NULL")?;
    for id in ids.query_map([memory], |r| r.get::<_, String>(0))? {
        if queue.query_row(
            "SELECT EXISTS(SELECT 1 FROM outbox WHERE source_id=?1 AND acknowledged=0)",
            [id?],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Unstable);
        }
    }
    Ok(())
}

impl<'a, K: KeyProvider> Collector<'a, K> {
    pub fn open(state: &Path, vault: &'a Vault<K>) -> Result<Self> {
        fs::create_dir_all(state)?;
        let state = dunce::canonicalize(state)?;
        let roots = registry::list(&state)?.roots;
        if roots.iter().any(|r| state.starts_with(r.path())) {
            return Err(Error::InvalidInput);
        }
        let ingress = queue::open(&state.join("ingress.sqlite3"), &roots)?;
        Ok(Self {
            state,
            vault,
            roots,
            ingress,
        })
    }

    fn central(&self) -> Result<Store<'a, K>> {
        Store::open_with_timeout(
            &self.state.join("memory.sqlite3"),
            self.vault,
            Duration::from_millis(100),
        )
    }

    pub fn pending(&self) -> Result<u64> {
        Ok(self.ingress.query_row(
            "SELECT count(*) FROM outbox WHERE acknowledged=0",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn mark_restart(&mut self) -> Result<()> {
        self.ingress
            .execute("UPDATE streams SET dirty=1 WHERE scanned=1", [])?;
        Ok(())
    }

    pub fn mark_dirty(&mut self, root_id: &str) -> Result<()> {
        if self
            .ingress
            .execute("UPDATE streams SET dirty=1 WHERE root_id=?1", [root_id])?
            != 1
        {
            return Err(Error::RootUnavailable);
        }
        Ok(())
    }

    pub fn capture(&mut self, root_id: &str) -> Result<CaptureReport> {
        let _guard = lock(&self.state)?;
        let root = self
            .roots
            .iter()
            .find(|r| r.id() == root_id)
            .cloned()
            .ok_or(Error::RootUnavailable)?;
        self.capture_root(&root)
    }

    fn capture_root(&mut self, root: &RegisteredRoot) -> Result<CaptureReport> {
        match queue::refresh(&mut self.ingress, &self.state, root.id())
            .and_then(|()| queue::capture(&mut self.ingress, self.vault, root))
        {
            Ok(report) => Ok(report),
            Err(error) => {
                self.mark_dirty(root.id())?;
                Err(error)
            }
        }
    }

    pub fn drain(&mut self) -> Result<ReconcileReport> {
        let _guard = lock(&self.state)?;
        let mut store = self.central()?;
        self.deliver(&mut store, &self.roots)
    }

    fn deliver(
        &self,
        store: &mut Store<'_, K>,
        roots: &[RegisteredRoot],
    ) -> Result<ReconcileReport> {
        let mut report = ReconcileReport::default();
        // Dependencies may span several roots of one project. Preserve their
        // order on failure while allowing unrelated projects to advance.
        let mut blocked = HashSet::new();
        let mut failure = None;
        for d in queue::pending(&self.ingress)? {
            let Some(root) = roots.iter().find(|r| r.id() == d.root_id) else {
                continue;
            };
            if blocked.contains(root.project()) {
                continue;
            }
            let item = if let Some(prior) = d.previous(&store.db, root)? {
                report.retried += 1;
                prior
            } else {
                let echo = if let Some(id) = &d.echo_plan {
                    store.is_projection_echo(id, &d.source_id, &d.sample)?
                } else {
                    false
                };
                match reconcile::receive(
                    store,
                    root,
                    d.source_id.clone(),
                    &d.sample,
                    Some(&d),
                    echo,
                ) {
                    Ok(item) => item,
                    Err(error) => {
                        blocked.insert(root.project());
                        failure.get_or_insert(error);
                        continue;
                    }
                }
            };
            // This is intentionally a second transaction, only after the
            // central event and the consumer cursor are durable together.
            if self.ingress.execute(
                "UPDATE outbox SET acknowledged=1 WHERE event_id=?1 AND acknowledged=0",
                [&d.event_id],
            )? != 1
            {
                return Err(Error::SequenceGap);
            }
            report.items.push(item);
            report.delivered += 1;
        }
        if let Some(error) = failure {
            return Err(error);
        }
        for root in roots {
            if self.ingress.execute(
                "UPDATE streams SET gap=0 WHERE root_id=?1 AND gap=1",
                [root.id()],
            )? == 1
            {
                report.gaps.push(root.id().into());
            }
        }
        Ok(report)
    }

    pub fn scan(&mut self, project: Option<&str>) -> Result<ReconcileReport> {
        let _guard = lock(&self.state)?;
        let roots: Vec<_> = self
            .roots
            .iter()
            .filter(|r| project.is_none_or(|p| r.project() == p))
            .cloned()
            .collect();
        self.scan_roots(&roots)
    }

    fn scan_roots(&mut self, roots: &[RegisteredRoot]) -> Result<ReconcileReport> {
        let mut captured = Vec::new();
        let mut blocked = HashSet::new();
        let mut failure = None;
        for root in roots {
            match self.capture_root(root) {
                Ok(report) => captured.push((root, report.seen)),
                Err(error) => {
                    // Capture the remaining streams even if this project cannot
                    // advance. Preserve ordering across its dependent roots.
                    blocked.insert(root.project());
                    failure.get_or_insert(error);
                }
            }
        }
        let ready: Vec<_> = roots
            .iter()
            .filter(|r| !blocked.contains(r.project()))
            .cloned()
            .collect();
        if ready.is_empty()
            && let Some(error) = failure.take()
        {
            return Err(error);
        }
        let mut store = self.central()?;
        let mut report = self.deliver(&mut store, &ready)?;
        let mut items: HashMap<_, _> = report
            .items
            .drain(..)
            .map(|item| (item.source_id.clone(), item))
            .collect();
        // Preserve discovery order and revisit an unchanged local file if a
        // central-only edit occurred since the last capture.
        for (root, seen) in captured {
            if blocked.contains(root.project()) {
                continue;
            }
            for (id, sample) in seen {
                let item = match items.remove(&id) {
                    Some(item) if item.action != "unchanged" => item,
                    _ => match reconcile::receive(&mut store, root, id, &sample, None, false) {
                        Ok(item) => item,
                        Err(error) => {
                            blocked.insert(root.project());
                            failure.get_or_insert(error);
                            break;
                        }
                    },
                };
                report.items.push(item);
            }
        }
        failure.map_or(Ok(report), Err)
    }

    pub fn recover(&mut self) -> Result<RecoveryReport> {
        let _registry = registry::read_lock(&self.state)?;
        let _guard = lock(&self.state)?;
        let roots = registry::list(&self.state)?.roots;
        if roots != self.roots {
            return Err(Error::RootUnavailable);
        }
        let mut store = self.central()?;
        let mut report = RecoveryReport::default();
        let pending=store.db.prepare(
            "SELECT p.plan_id,p.root_id,p.binding_id FROM plans p JOIN operations o USING(plan_id)
             WHERE o.status='prepared' ORDER BY o.position")?
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (plan, root_id, binding) in pending {
            let root = roots
                .iter()
                .find(|r| r.id() == root_id)
                .ok_or(Error::RootUnavailable)?;
            if roots
                .iter()
                .any(|r| r.id() != root_id && r.path() == root.path())
            {
                return Err(Error::ScopeMismatch);
            }
            let mut drift = None;
            for d in queue::pending(&self.ingress)?
                .into_iter()
                .filter(|d| d.source_id.as_str() == binding)
            {
                if d.previous(&store.db, root)?.is_some() {
                    continue;
                }
                if store.is_projection_echo(&plan, &d.source_id, &d.sample)? {
                    self.ingress.execute(
                        "UPDATE outbox SET echo_plan=?2 WHERE event_id=?1",
                        params![d.event_id, plan],
                    )?;
                } else {
                    drift = Some(d.sample);
                    break;
                }
            }
            match store.recover_projection(&plan, root, drift) {
                Ok(_) => report.recovered_plans.push(plan),
                Err(Error::StaleVersion)
                    if store.db.query_row(
                        "SELECT status='rejected' FROM plans WHERE plan_id=?1",
                        [&plan],
                        |r| r.get::<_, bool>(0),
                    )? => {}
                Err(e) => return Err(e),
            }
        }
        let earlier = self.deliver(&mut store, &roots)?;
        // After downtime the latest bytes are observable, but no filesystem
        // scan can establish that every intermediate value was seen.
        self.mark_restart()?;
        let current = self.scan_roots(&roots)?;
        report.items = earlier.items;
        report.items.extend(current.items);
        report.gaps = earlier.gaps;
        report.gaps.extend(current.gaps);
        report.gaps.sort();
        report.gaps.dedup();
        report.delivered = earlier.delivered + current.delivered;
        report.retried = earlier.retried + current.retried;
        report.conflicts = store
            .conflicts()?
            .into_iter()
            .map(|c| c.conflict_id)
            .collect();
        report.pending_plans = store
            .db
            .prepare(
                "SELECT plan_id FROM plans WHERE status IN ('planned','prepared')
             UNION SELECT plan_id FROM merge_plans WHERE applied_position IS NULL ORDER BY plan_id",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(report)
    }
}
