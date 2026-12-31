//! A projection receipt only proves publication. Caller observations are
//! scoped to one binding watermark and never enter the durable event log.
mod curation;
mod history;
pub use curation::Curation;
pub(super) use curation::Policy;
mod lineage;
mod wire;
use super::{Store, diagnose};
use crate::{
    Error, Result, collector,
    model::{Harness, project_scope},
    registry,
};
pub use history::{
    Agent, EvidenceCapacity, EvidenceReceipt, SIGNED_LIMIT, SessionReport, SignedOutcome,
    StoredEvidence, read_agent_cursor,
};
pub use lineage::{Lineage, LineageInput};
use rusqlite::{Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    SessionLoaded,
    ToolRead,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    memory_id: String,
    source_id: String,
    version: u64,
    binding_position: u64,
    #[serde(deserialize_with = "wire::label")]
    kind: Kind,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoadEvidence {
    schema_version: u32,
    #[serde(deserialize_with = "wire::observations")]
    observations: Vec<Observation>,
}

impl LoadEvidence {
    pub fn read(input: impl Read) -> Result<Self> {
        read_input(input)
    }
}

fn read_input<T: DeserializeOwned>(input: impl Read) -> Result<T> {
    const LIMIT: u64 = 64 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::InvalidInput);
    }
    wire::parse(&bytes)
}

#[derive(Serialize)]
pub struct LoadStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    pub root_id: String,
    pub memory_id: String,
    pub source_id: String,
    pub harness: Harness,
    pub version: u64,
    pub binding_position: u64,
    pub file_published: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication_plan_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lineage: Option<Lineage>,
    pub export_blockers: Vec<&'static str>,
    pub feedback_blockers: Vec<&'static str>,
    pub feedback_requires_signature: bool,
    pub session_loaded: &'static str,
    pub tool_read: &'static str,
    pub accepts_evidence: bool,
    pub recorded_sessions: usize,
    pub authenticated_sessions: usize,
}

struct Endpoints {
    items: Vec<LoadStatus>,
    positions: HashMap<String, usize>,
}

impl Endpoints {
    fn matching_unsigned(&self, event: &Observation) -> Option<usize> {
        self.matching(event)
            .filter(|&i| !self.items[i].feedback_requires_signature)
    }

    fn matching(&self, event: &Observation) -> Option<usize> {
        let &index = self.positions.get(&event.source_id)?;
        let item = &self.items[index];
        (item.accepts_evidence
            && item.memory_id == event.memory_id
            && item.version == event.version
            && item.binding_position == event.binding_position)
            .then_some(index)
    }
}

impl LoadStatus {
    fn apply(&mut self, kind: Kind) {
        match kind {
            Kind::SessionLoaded => self.session_loaded = "reported",
            Kind::ToolRead => self.tool_read = "reported",
        }
    }
}

impl<K> Store<'_, K> {
    pub fn load_status(
        &self,
        project: &str,
        evidence: Option<LoadEvidence>,
    ) -> Result<Vec<LoadStatus>> {
        self.filtered_status(project, evidence, false)
    }

    pub fn authenticated_status(&self, project: &str) -> Result<Vec<LoadStatus>> {
        self.filtered_status(project, None, true)
    }

    /// Imported file names are deliberately absent from the event log.
    /// Match directory metadata to eligible bindings without opening bodies.
    pub fn library_status(&self, project: &str) -> Result<Vec<LoadStatus>> {
        let mut items = self.load_status(project, None)?;
        let mut by_root = HashMap::new();
        for item in &mut items {
            if item.export_blockers.is_empty() && item.harness != Harness::Codex {
                by_root
                    .entry(item.root_id.as_str())
                    .or_insert_with(HashMap::new)
                    .insert(item.source_id.as_str(), &mut item.file_name);
            }
        }
        let roots = registry::list(diagnose::state(&self.db)?)?;
        for root in &roots.roots {
            if root.project() != project || root.harness() == Harness::Codex {
                continue;
            }
            let Some(mut labels) = by_root.remove(root.id()) else {
                continue;
            };
            // Unavailable roots, linked files and missing names get ID-only labels.
            let Ok(inventory) = crate::adapter::discover_for_capture(root) else {
                continue;
            };
            let linked: HashSet<_> = inventory.linked.iter().map(|id| id.as_str()).collect();
            for file in inventory.items {
                let id = file.source_id().as_str();
                if linked.contains(id) {
                    continue;
                }
                if let Some(slot) = labels.remove(id) {
                    *slot = file
                        .path()
                        .file_name()
                        .and_then(|name| name.to_str())
                        .filter(|name| !name.chars().any(char::is_control))
                        .map(str::to_owned);
                }
            }
        }
        Ok(items)
    }

    fn filtered_status(
        &self,
        project: &str,
        evidence: Option<LoadEvidence>,
        authenticated_only: bool,
    ) -> Result<Vec<LoadStatus>> {
        self.with_endpoints(
            project,
            TransactionBehavior::Deferred,
            None,
            |tx, scope, mut endpoints| {
                history::aggregate(tx, scope, &mut endpoints, authenticated_only)?;
                if let Some(report) = evidence {
                    if report.schema_version != registry::SCHEMA_VERSION
                        || report.observations.is_empty()
                    {
                        return Err(Error::InvalidInput);
                    }
                    for event in report.observations {
                        let index = endpoints
                            .matching_unsigned(&event)
                            .ok_or(Error::InvalidInput)?;
                        endpoints.items[index].apply(event.kind);
                    }
                }
                Ok(endpoints.items)
            },
        )
    }

    // Reuse the same policy, bindings and read snapshot for every evidence path.
    // Recording reserves a writer before checking the current version.
    fn with_endpoints<T>(
        &self,
        project: &str,
        behavior: TransactionBehavior,
        selected: Option<&HashSet<&str>>,
        action: impl FnOnce(&Transaction<'_>, &str, Endpoints) -> Result<T>,
    ) -> Result<T> {
        if project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        let dir = diagnose::state(&self.db)?;
        let _registry = registry::read_lock(dir)?;
        let _capture = collector::lock(dir)?;
        self.with_endpoints_locked(project, behavior, selected, action)
    }

    // A session hook already holds shared locks and uses a read-only store.
    fn with_endpoints_locked<T>(
        &self,
        project: &str,
        behavior: TransactionBehavior,
        selected: Option<&HashSet<&str>>,
        action: impl FnOnce(&Transaction<'_>, &str, Endpoints) -> Result<T>,
    ) -> Result<T> {
        let dir = diagnose::state(&self.db)?;
        let scope = project_scope(project);
        let roots = registry::list(dir)?;
        let harnesses: HashMap<_, _> = roots
            .roots
            .iter()
            .filter(|r| r.project() == project)
            .map(|r| (r.id(), r.harness()))
            .collect();
        let tx = Transaction::new_unchecked(&self.db, behavior)?;
        // A writer needs all bindings of the submitted memories, but no other
        // project's revisions or unrelated entries in a large project.
        let reports: HashMap<_, _> = diagnose::assessments(&tx, &scope, selected, false)?
            .into_iter()
            .map(|a| (a.report.memory_id.clone(), a))
            .collect();
        let checks = lineage::Checks::read(&tx, &scope, &reports)?;
        let mut items = Vec::new();
        let mut positions = HashMap::new();
        {
            // The confirmation must still be the binding's last observation.
            // Undo can also be confirmed at the same central version.
            let filter = if selected.is_some() {
                "AND r.memory_id IN (SELECT value FROM json_each(?2))"
            } else {
                ""
            };
            let mut stmt = tx.prepare(&format!(
                "SELECT b.memory_id,b.source_id,b.root_id,b.position,r.version,
                b.last_body=r.body AND b.last_action IN ('created','adopted','confirmed'),
                (SELECT p.plan_id FROM plans p JOIN operations o USING(plan_id)
                       JOIN events e ON e.position=p.position
                       JOIN events c ON c.position=o.position
                       WHERE p.memory_id=r.memory_id AND p.scope=r.scope AND p.version=r.version
                       AND p.binding_id=b.binding_id AND b.binding_id=b.source_id AND p.root_id=b.root_id
                       AND p.parent_id=b.parent_id AND p.relative_path=b.relative_path
                       AND p.harness='claude' AND p.status='confirmed' AND p.expected_ref=o.expected_ref
                       AND o.position=b.position AND o.status='confirmed'
                       AND o.expected_ref=b.last_body AND b.last_action='confirmed'
                       AND c.memory_id=r.memory_id AND c.scope=r.scope AND c.version=r.version
                       AND c.causation_id=o.operation_id AND o.operation_id='op-'||p.plan_id
                       AND json_extract(c.payload,'$[0].phase')='projection_observed'
                       AND json_extract(c.payload,'$[0].plan_id')=p.plan_id
                       AND e.memory_id=r.memory_id AND e.scope=r.scope AND e.version=r.version
                       AND e.event_id=p.plan_id AND json_extract(e.payload,'$[0].plan.head')=r.body
                       AND json_extract(e.payload,'$[0].plan.endpoint.binding_id')=b.binding_id
                       AND json_extract(e.payload,'$[0].plan.endpoint.root_id')=b.root_id
                       AND json_extract(e.payload,'$[0].plan.output')=b.last_body
                       AND json_type(e.payload,'$[0].plan.undo_of')='null'),
                b.last_body,
                EXISTS(SELECT 1 FROM evidence_agents a
                       WHERE a.scope=r.scope AND a.root_id=b.root_id AND a.revoked=0)
               FROM bindings b JOIN revisions r ON r.memory_id=b.memory_id
               WHERE r.scope=?1 {filter} AND b.source_id IS NOT NULL AND b.root_id IS NOT NULL
               AND r.version=(SELECT MAX(version) FROM revisions WHERE memory_id=r.memory_id)
               ORDER BY b.memory_id,b.source_id",
            ))?;
            let mut rows = match selected {
                Some(ids) => stmt.query([&scope, &serde_json::to_string(ids)?])?,
                None => stmt.query([&scope])?,
            };
            while let Some(row) = rows.next()? {
                let memory_id: String = row.get(0)?;
                let source_id: String = row.get(1)?;
                let root_id: String = row.get(2)?;
                let Some(&harness) = harnesses.get(root_id.as_str()) else {
                    continue;
                };
                let assessment = reports.get(&memory_id).ok_or(Error::DatabaseIncompatible)?;
                let publication_plan_id: Option<String> = row.get(6)?;
                let published = publication_plan_id.is_some();
                let current = row.get::<_, Option<bool>>(5)?.unwrap_or(false);
                let feedback_requires_signature = assessment.merge.is_some();
                let export_blockers = assessment.report.reasons.clone();
                let feedback_blockers = if feedback_requires_signature {
                    let body: Option<String> = row.get(7)?;
                    checks.blockers(
                        assessment,
                        &source_id,
                        &root_id,
                        body.as_deref().filter(|_| published),
                        row.get(8)?,
                    )
                } else {
                    let mut reasons = export_blockers.clone();
                    if !current && !published {
                        reasons.push("endpoint-not-current");
                    }
                    reasons
                };
                positions.insert(source_id.clone(), items.len());
                items.push(LoadStatus {
                    file_name: None,
                    lineage: checks.outputs.get(&memory_id).cloned(),
                    root_id,
                    memory_id,
                    source_id,
                    harness,
                    binding_position: row.get(3)?,
                    version: row.get(4)?,
                    file_published: if published { "confirmed" } else { "unknown" },
                    session_loaded: "unknown",
                    tool_read: "unknown",
                    accepts_evidence: feedback_blockers.is_empty(),
                    publication_plan_id,
                    export_blockers,
                    feedback_requires_signature,
                    feedback_blockers,
                    recorded_sessions: 0,
                    authenticated_sessions: 0,
                });
            }
        }
        let result = action(&tx, &scope, Endpoints { items, positions })?;
        tx.commit()?;
        Ok(result)
    }
}
