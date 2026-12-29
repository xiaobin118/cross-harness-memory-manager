//! Source changes are evidence, never permission to overwrite the endpoint.
mod tracking;

pub use crate::store::MemorySummary;
use crate::{
    Error, Result, adapter,
    collector::{Delivery, Sample},
    keys::{KeyProvider, SystemKeys},
    model::{Access, RegisteredRoot, SnapshotInput, SourceId},
    store::{Decision, DecisionBatch, Revision, Store},
    vault::{BodyRef, Vault},
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

pub fn open_vault(state: &Path) -> Result<Vault<SystemKeys>> {
    let dir = state.join("vault");
    match fs::read_to_string(state.join("key-id")) {
        Ok(id) => Vault::new(&dir, id.trim(), SystemKeys),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vault::unconfigured(dir, SystemKeys)),
        Err(e) => Err(e.into()),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanItem {
    pub source_id: SourceId,
    pub memory_id: String,
    pub version: u64,
    pub action: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Created,
    Adopted,
    Confirmed,
    Projection,
    Conflict,
    Missing,
    Review,
    Rejected,
}

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Adopted => "adopted",
            Self::Confirmed => "confirmed",
            Self::Projection => "projection",
            Self::Conflict => "conflict",
            Self::Missing => "missing",
            Self::Review => "review",
            Self::Rejected => "rejected",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub(crate) source_id: SourceId,
    pub(crate) root_id: String,
    pub(crate) local: Option<BodyRef>,
    previous: Option<u64>,
    action: Action,
    conflict_id: Option<String>,
}

impl Observation {
    pub(crate) fn action(&self) -> &'static str {
        self.action.as_str()
    }
}

struct Binding {
    memory: String,
    position: u64,
    baseline: Option<BodyRef>,
    latest: Option<BodyRef>,
    last_action: Option<String>,
    last_head: Option<u64>,
    last_rejected: bool,
}

fn binding<K>(store: &Store<'_, K>, id: &SourceId) -> Result<Option<Binding>> {
    let row = store
        .db
        .query_row(
            "SELECT memory_id, position, baseline, last_body, last_action, last_head, last_rejected
         FROM bindings WHERE source_id=?1",
            [id.as_str()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()?;
    row.map(
        |(memory, position, base, latest, last_action, last_head, last_rejected)| {
            Ok(Binding {
                memory,
                position,
                baseline: base.as_deref().map(serde_json::from_str).transpose()?,
                latest: latest.as_deref().map(serde_json::from_str).transpose()?,
                last_action,
                last_head,
                last_rejected,
            })
        },
    )
    .transpose()
}

pub(crate) fn new_id() -> Result<String> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| Error::RandomUnavailable)?;
    Ok(format!("{:032x}", u128::from_be_bytes(id)))
}

enum ObservedSnapshot {
    Present(SnapshotInput),
    Missing,
    Unreadable,
}

// An echo or repeated observation still confirms the outbox sequence. It
// must not move the binding baseline, reopen a conflict or issue a revision.
fn unchanged<K: KeyProvider>(
    store: &mut Store<'_, K>,
    root: &RegisteredRoot,
    item: ScanItem,
    delivery: Option<&Delivery>,
) -> Result<ScanItem> {
    if let Some(d) = delivery {
        let batch = DecisionBatch::new(&d.event_id, &item.memory_id, root.project(), d.decision())
            .with_stream(&d.collector_id, d.seq);
        store.commit_internal(Some(item.version), batch)?;
    }
    Ok(item)
}

pub(crate) fn receive<K: KeyProvider>(
    store: &mut Store<'_, K>,
    root: &RegisteredRoot,
    id: SourceId,
    sample: &Sample,
    delivery: Option<&Delivery>,
    echo: bool,
) -> Result<ScanItem> {
    let prior = binding(store, &id)?;
    if echo {
        let memory_id = prior.ok_or(Error::Missing)?.memory;
        let version = store.head(&memory_id)?.ok_or(Error::Missing)?.version;
        return unchanged(
            store,
            root,
            ScanItem {
                source_id: id,
                memory_id,
                version,
                action: "unchanged".into(),
            },
            delivery,
        );
    }
    let snapshot = match sample {
        Sample::Present(body) => {
            let input = store.vault.snapshot(body)?;
            if input.source_id != id
                || input.evidence.root_id != root.id()
                || input.evidence.scope != Some(crate::model::project_scope(root.project()))
            {
                return Err(Error::ScopeMismatch);
            }
            ObservedSnapshot::Present(input)
        }
        Sample::Missing => ObservedSnapshot::Missing,
        Sample::Unreadable => ObservedSnapshot::Unreadable,
    };
    observe(store, root, id, prior, snapshot, delivery)
}

/// Terminal states are compared by exact bytes first. Only a newly observed
/// value needs a new blob. A central-only edit reuses the endpoint's last blob.
fn observe<K: KeyProvider>(
    store: &mut Store<'_, K>,
    root: &RegisteredRoot,
    source_id: SourceId,
    prior: Option<Binding>,
    snapshot: ObservedSnapshot,
    delivery: Option<&Delivery>,
) -> Result<ScanItem> {
    let memory_id = match &prior {
        None => new_id()?,
        Some(b) => b.memory.clone(),
    };
    let head = store.head(&memory_id)?;
    let expected = head.as_ref().map(|h| h.version);
    if prior.is_some() != head.is_some() {
        return Err(Error::StaleVersion);
    }
    let mut item = ScanItem {
        source_id: source_id.clone(),
        memory_id,
        version: expected.unwrap_or_default(),
        action: "unchanged".into(),
    };
    let latest = prior
        .as_ref()
        .and_then(|b| b.latest.as_ref().or(b.baseline.as_ref()));
    let (local, action) = match snapshot {
        ObservedSnapshot::Missing => (None, Action::Missing),
        ObservedSnapshot::Unreadable => (None, Action::Review),
        ObservedSnapshot::Present(input) => {
            let previous = latest.map(|r| store.vault.snapshot(r)).transpose()?;
            let comparable = previous.as_ref().filter(|p| p.evidence == input.evidence);
            let identical = comparable.is_some_and(|p| {
                p.fingerprint == input.fingerprint && (!input.must_seal || p.must_seal)
            });
            if identical
                && let Some(b) = &prior
                && !matches!(b.last_action.as_deref(), Some("missing" | "unreadable"))
                && (b.last_head == expected || b.last_rejected)
            {
                return unchanged(store, root, item, delivery);
            }
            let action = match (&prior, &head) {
                (Some(b), _)
                    if b.last_rejected
                        && let Some(p) = comparable
                        && adapter::normalized(p)? == adapter::normalized(&input)? =>
                {
                    Action::Rejected
                }
                (Some(b), Some(current)) => compare(store.vault, b, &input, current)?,
                _ => Action::Created,
            };
            let body = if let Some(reference) = latest.filter(|_| identical) {
                reference.clone()
            } else if let Some(reference) = delivery.and_then(Delivery::body) {
                if reference.indexable().is_some()
                    && (latest.is_some_and(|r| r.indexable().is_none())
                        || head.as_ref().is_some_and(|h| h.body.indexable().is_none()))
                {
                    store.vault.put_sensitive(input)?
                } else {
                    reference.clone()
                }
            } else if latest.is_some_and(|r| r.indexable().is_none())
                || head.as_ref().is_some_and(|h| h.body.indexable().is_none())
            {
                store.vault.put_sensitive(input)?
            } else {
                store.vault.put(input)?
            };
            (Some(body), action)
        }
    };
    if local.is_none()
        && prior.as_ref().and_then(|b| b.last_action.as_deref())
            == Some(if action == Action::Review {
                "unreadable"
            } else {
                action.as_str()
            })
    {
        return unchanged(store, root, item, delivery);
    }

    let event_id = match delivery {
        Some(d) => d.event_id.clone(),
        None => new_id()?,
    };
    let mut observation = Observation {
        source_id,
        root_id: root.id().into(),
        local,
        previous: prior.as_ref().map(|b| b.position),
        action,
        conflict_id: None,
    };
    let start = |decision| DecisionBatch::new(&event_id, &item.memory_id, root.project(), decision);
    let body = || observation.local.clone().ok_or(Error::InvalidInput);
    let batch = match action {
        Action::Created | Action::Adopted => {
            start(Decision::Revise { body: body()? }).and(Decision::Track(observation))
        }
        Action::Conflict => {
            let conflict_id = new_id()?;
            observation.conflict_id = Some(conflict_id.clone());
            start(Decision::OpenConflict {
                conflict_id,
                base: prior.and_then(|b| b.baseline).ok_or(Error::InvalidInput)?,
                ours: head.ok_or(Error::InvalidInput)?.body,
                theirs: body()?,
            })
            .and(Decision::Track(observation))
        }
        _ => start(Decision::Track(observation)),
    };
    let batch = match delivery {
        Some(d) => batch.and(d.decision()).with_stream(&d.collector_id, d.seq),
        None => batch,
    };
    item.version = store.commit_internal(expected, batch)?.version;
    item.action = action.as_str().into();
    Ok(item)
}

fn compare<K: KeyProvider>(
    vault: &Vault<K>,
    binding: &Binding,
    local: &SnapshotInput,
    head: &Revision,
) -> Result<Action> {
    let Some(base) = &binding.baseline else {
        return Ok(Action::Review);
    };
    let base = vault.snapshot(base)?;
    let central = vault.snapshot(&head.body)?;
    if base.evidence.rule_version != local.evidence.rule_version
        || base.evidence.role != local.evidence.role
    {
        return Ok(Action::Review);
    }
    let base = adapter::normalized(&base)?;
    let local = adapter::normalized(local)?;
    let central = adapter::normalized(&central)?;
    Ok(if local == central {
        Action::Confirmed
    } else if local == base {
        Action::Projection
    } else if central == base {
        Action::Adopted
    } else {
        Action::Conflict
    })
}

/// Only a complete directory enumeration can provide evidence of absence.
/// Capture known IDs first so a concurrent registration cannot appear missing.
pub fn scan<K: KeyProvider>(
    store: &mut Store<'_, K>,
    roots: &[RegisteredRoot],
) -> Result<Vec<ScanItem>> {
    crate::registry::validate_roots(roots)?;
    let mut report = Vec::new();
    for root in roots {
        let mut unseen = {
            let mut stmt=store.db.prepare(
                "SELECT source_id,position FROM bindings WHERE root_id=?1 AND source_id IS NOT NULL"
            )?;
            let rows = stmt.query_map([root.id()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?))
            })?;
            rows.collect::<rusqlite::Result<BTreeMap<_, _>>>()?
        };
        for item in adapter::discover(root)? {
            let id = item.source_id();
            unseen.remove(id.as_str());
            if item.access() == Access::InventoryOnly {
                continue;
            }
            let prior = binding(store, id)?;
            let snapshot = match adapter::read(&item) {
                Ok(value) => ObservedSnapshot::Present(value),
                Err(Error::InventoryOnly) if prior.is_some() => ObservedSnapshot::Unreadable,
                Err(Error::InventoryOnly) => continue,
                Err(e) => return Err(e),
            };
            report.push(observe(store, root, id.clone(), prior, snapshot, None)?);
        }
        if !unseen.is_empty() {
            let present = adapter::present_sources(root)?;
            for (id, position) in unseen {
                if present.contains(&id) {
                    continue;
                }
                let id = SourceId::stored(id);
                let prior = binding(store, &id)?.ok_or(Error::StaleVersion)?;
                if prior.position != position {
                    return Err(Error::StaleVersion);
                }
                report.push(observe(
                    store,
                    root,
                    id,
                    Some(prior),
                    ObservedSnapshot::Missing,
                    None,
                )?);
            }
        }
    }
    Ok(report)
}
