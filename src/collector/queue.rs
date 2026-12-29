//! Local capture never requires a central connection. The collector holds
//! the ingress lock across discovery, privacy labels and queue updates.
use super::{CaptureReport, Delivery, Sample};
use crate::{
    Error, Result, adapter,
    keys::KeyProvider,
    model::{Access, RegisteredRoot, SourceId},
    reconcile::new_id,
    vault::{BodyRef, Vault},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::{from_str, to_string};
use std::{collections::BTreeMap, path::Path, time::Duration};

pub(super) fn open(path: &Path, roots: &[RegisteredRoot]) -> Result<Connection> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(Error::DatabaseIncompatible);
    }
    db.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? {
        0 => {
            tx.execute_batch(include_str!("../../migrations/002_ingress.sql"))?;
            tx.pragma_update(None, "user_version", 1)?;
        }
        1 => {}
        _ => return Err(Error::DatabaseIncompatible),
    }
    tx.execute_batch(include_str!(
        "../../migrations/002_ingress_capture_times.sql"
    ))?;
    for root in roots {
        tx.execute("INSERT INTO streams(root_id,collector_id) VALUES(?1,?2) ON CONFLICT(root_id) DO NOTHING",
            params![root.id(),new_id()?])?;
    }
    tx.commit()?;
    Ok(db)
}

struct Last {
    sample: Sample,
    body: Option<BodyRef>,
}

// Import previously published endpoints even if the first scan finds the
// target already gone. Central metadata is a hint, never a capture lock.
pub(super) fn refresh(db: &mut Connection, state: &Path, root: &str) -> Result<()> {
    let Ok(central) = Connection::open_with_flags(
        state.join("memory.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return Ok(());
    };
    central.busy_timeout(Duration::ZERO)?;
    if !matches!(
        central.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)),
        // Capture can precede Store::open. These versions share the
        // binding, revision and operation fields used by refresh.
        Ok(4..=7)
    ) {
        return Ok(());
    }
    let mut stmt = central.prepare(
        "SELECT b.source_id,b.last_body,b.last_action,json_extract(r.body,'$.ciphertext_hash') IS NOT NULL
         FROM bindings b JOIN revisions r USING(memory_id)
         WHERE b.root_id=?1 AND b.source_id IS NOT NULL
         AND r.version=(SELECT max(version) FROM revisions WHERE memory_id=b.memory_id)
         AND NOT EXISTS(SELECT 1 FROM plans p JOIN operations o USING(plan_id)
            WHERE p.binding_id=b.binding_id AND o.status='prepared')")?;
    let mut rows = stmt.query([root])?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let encoded: Option<String> = row.get(1)?;
        let action: Option<String> = row.get(2)?;
        let body: Option<BodyRef> = encoded.as_deref().map(from_str).transpose()?;
        if row.get::<_, bool>(3)? || matches!(body, Some(BodyRef::Sensitive(_))) {
            tx.execute("INSERT OR IGNORE INTO sealed_sources VALUES(?1)", [&id])?;
        }
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM outbox WHERE source_id=?1 AND acknowledged=0)",
            [&id],
            |r| r.get::<_, bool>(0),
        )? {
            continue;
        }
        let sample = match action.as_deref() {
            Some("missing") => Sample::Missing,
            Some("unreadable") => Sample::Unreadable,
            _ => match body {
                Some(b) => Sample::Present(b),
                None => continue,
            },
        };
        tx.execute(
            "INSERT INTO inventory(root_id,source_id,sample,last_body) VALUES(?1,?2,?3,?4)
            ON CONFLICT(source_id) DO UPDATE SET sample=excluded.sample,
            last_body=coalesce(excluded.last_body,inventory.last_body)
            WHERE inventory.sample!=excluded.sample",
            params![root, id, to_string(&sample)?, encoded],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn previous(db: &Connection, root: &str) -> Result<BTreeMap<String, Last>> {
    let mut entries = BTreeMap::new();
    let mut stmt =
        db.prepare("SELECT source_id,sample,last_body FROM inventory WHERE root_id=?1")?;
    let mut rows = stmt.query([root])?;
    while let Some(r) = rows.next()? {
        let body: Option<String> = r.get(2)?;
        entries.insert(
            r.get(0)?,
            Last {
                sample: from_str(&r.get::<_, String>(1)?)?,
                body: body.as_deref().map(from_str).transpose()?,
            },
        );
    }
    Ok(entries)
}

pub(super) fn capture<K: KeyProvider>(
    db: &mut Connection,
    vault: &Vault<K>,
    root: &RegisteredRoot,
) -> Result<CaptureReport> {
    let discovery = adapter::discover_for_capture(root)?;
    // Deduplication may now prefer a different name, even one the adapter
    // does not read. Block export of every previously tracked alias before
    // capture can fail (e.g. no key). No sequence or cursor advances here.
    if !discovery.linked.is_empty() {
        let labels = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for source in discovery.linked {
            labels.execute(
                "INSERT OR IGNORE INTO sealed_sources
                 SELECT source_id FROM inventory WHERE source_id=?1",
                [source.as_str()],
            )?;
        }
        labels.commit()?;
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (stream, mut seq, dirty): (String, u64, bool) = tx.query_row(
        "SELECT collector_id,seq,dirty FROM streams WHERE root_id=?1",
        [root.id()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut known = previous(&tx, root.id())?;
    let mut report = CaptureReport::default();
    let mut record = |id: SourceId, sample: Sample, prior: Option<Last>| -> Result<()> {
        if prior.is_none_or(|p| p.sample != sample) {
            seq += 1;
            let encoded = to_string(&sample)?;
            tx.execute(
                "INSERT INTO outbox(collector_id,seq,event_id,root_id,source_id,sample)
                VALUES(?1,?2,?3,?4,?5,?6)",
                params![stream, seq, new_id()?, root.id(), id.as_str(), encoded],
            )?;
            tx.execute(
                "INSERT INTO inventory(root_id,source_id,sample,last_body) VALUES(?1,?2,?3,?4)
                ON CONFLICT(source_id) DO UPDATE SET sample=excluded.sample,
                last_body=coalesce(excluded.last_body,inventory.last_body)",
                params![
                    root.id(),
                    id.as_str(),
                    encoded,
                    sample.body().map(to_string).transpose()?
                ],
            )?;
            report.queued += 1;
        }
        report.seen.push((id, sample));
        Ok(())
    };
    for item in discovery.items {
        let source = item.source_id();
        let prior = known.remove(source.as_str());
        if item.access() == Access::InventoryOnly {
            continue;
        }
        let sample = match adapter::read(&item) {
            Ok(input) => {
                let sealed: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sealed_sources WHERE source_id=?1)",
                    [source.as_str()],
                    |r| r.get(0),
                )?;
                let previous = prior.as_ref().and_then(|p| p.body.as_ref());
                let body = if let Some(body) = previous {
                    let old = vault.snapshot(body)?;
                    if old.evidence != input.evidence || old.source_id != *source {
                        return Err(Error::ScopeMismatch);
                    }
                    if old.fingerprint == input.fingerprint
                        && (!(input.must_seal || sealed) || old.must_seal)
                    {
                        body.clone()
                    } else if old.must_seal || sealed {
                        vault.put_sensitive(input)?
                    } else {
                        vault.put(input)?
                    }
                } else if sealed {
                    vault.put_sensitive(input)?
                } else {
                    vault.put(input)?
                };
                Sample::Present(body)
            }
            Err(Error::InventoryOnly) if prior.is_some() => Sample::Unreadable,
            Err(Error::InventoryOnly) => continue,
            Err(err) => return Err(err),
        };
        record(source.clone(), sample, prior)?;
    }
    if !known.is_empty() {
        let visible = adapter::present_sources(root)?;
        for (id, prior) in known {
            if !visible.contains(&id) {
                record(SourceId::stored(id), Sample::Missing, Some(prior))?;
            }
        }
    }
    tx.execute(
        "UPDATE streams SET seq=?2,dirty=0,gap=gap OR ?3,scanned=1 WHERE root_id=?1",
        params![root.id(), seq, dirty],
    )?;
    tx.commit()?;
    Ok(report)
}

pub(super) fn pending(db: &Connection) -> Result<Vec<Delivery>> {
    let mut stmt = db.prepare(
        "SELECT o.event_id,o.collector_id,o.seq,o.root_id,o.source_id,o.sample,o.echo_plan
         FROM outbox o JOIN streams s ON o.collector_id=s.collector_id AND o.root_id=s.root_id
         WHERE o.acknowledged=0 ORDER BY o.position",
    )?;
    let mut rows = stmt.query([])?;
    let mut deliveries = Vec::new();
    while let Some(r) = rows.next()? {
        deliveries.push(Delivery {
            event_id: r.get(0)?,
            collector_id: r.get(1)?,
            seq: r.get(2)?,
            root_id: r.get(3)?,
            source_id: SourceId::stored(r.get(4)?),
            sample: from_str(&r.get::<_, String>(5)?)?,
            echo_plan: r.get(6)?,
        });
    }
    Ok(deliveries)
}
