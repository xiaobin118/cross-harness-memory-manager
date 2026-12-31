//! Explicit preview, backup and recoverable publication to an owned Markdown
//! endpoint. A stored snapshot reference pins exact bytes, including CRLF.
mod log;
use crate::{
    Error, Result, adapter, file_ops,
    keys::KeyProvider,
    model::{
        Binding, CanonicalRevision, Descriptor, Harness, RegisteredRoot, ResourceRole,
        SnapshotEvidence, SnapshotInput, SourceId, project_scope,
    },
    reconcile::new_id,
    store::{Decision, DecisionBatch, Store},
    vault::{BodyRef, Vault},
};
pub(crate) use log::historical_publication;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{fs::File, path::Path};

const PATH: &str = "shared.md";
// v1 has no grant for exporting sealed content, even on an unlocked system.
const POLICY: u32 = 1;

#[derive(Debug, Serialize)]
pub struct PlanView {
    pub plan_id: String,
    pub binding_id: String,
    pub memory_id: String,
    pub version: u64,
    pub action: &'static str,
    pub root_id: String,
    pub path: &'static str,
    pub policy_version: u32,
    pub undo_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProjectionReceipt {
    pub operation_id: String,
    pub position: u64,
    pub version: u64,
    pub changed: bool,
}

#[derive(Serialize)]
pub struct ProjectionDiff {
    pub plan: PlanView,
    pub before: Option<String>,
    pub after: Option<String>,
}

pub struct Target {
    pub root_id: String,
    pub version: u64,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    binding_id: String,
    root_id: String,
    parent_id: String,
}

impl Endpoint {
    fn check(&self, root: &RegisteredRoot) -> Result<()> {
        if root.id() != self.root_id
            || root.harness() != Harness::Claude
            || SourceId::derive(root.id(), Path::new(PATH))?.as_str() != self.binding_id
        {
            return Err(Error::ScopeMismatch);
        }
        if file_ops::parent_id(root)? != self.parent_id {
            return Err(Error::UnsafePath);
        }
        Ok(())
    }

    fn read(&self, root: &RegisteredRoot) -> Result<Option<SnapshotInput>> {
        self.check(root)?;
        // Validate the exact case of the owned name, even on Windows.
        adapter::render(
            &CanonicalRevision { bytes: Vec::new() },
            &Binding::manager_owned(root, PATH)?,
        )?;
        let descriptor = Descriptor::new(root, PATH.into(), Some(ResourceRole::ClaudeShared))?;
        let input = match adapter::read(&descriptor) {
            Ok(snapshot) if snapshot.must_seal => return Err(Error::UnsafePath),
            Ok(snapshot) => Some(snapshot),
            Err(Error::Missing) => None,
            Err(e) => return Err(e),
        };
        self.check(root)?;
        Ok(input)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    plan_id: String,
    memory_id: String,
    scope: String,
    version: u64,
    head: BodyRef,
    endpoint: Endpoint,
    watermark: u64,
    baseline: Option<BodyRef>,
    output: Option<BodyRef>,
    policy: u32,
    correlation: String,
    undo_of: Option<String>,
}

impl Plan {
    fn operation_id(&self) -> String {
        format!("op-{}", self.plan_id)
    }
    fn view(&self) -> PlanView {
        PlanView {
            plan_id: self.plan_id.clone(),
            binding_id: self.endpoint.binding_id.clone(),
            memory_id: self.memory_id.clone(),
            version: self.version,
            action: match (&self.baseline, &self.output) {
                (a, b) if a == b => "unchanged",
                (None, Some(_)) => "create",
                (Some(_), Some(_)) => "replace",
                (_, None) => "remove",
            },
            root_id: self.endpoint.root_id.clone(),
            path: PATH,
            policy_version: self.policy,
            undo_of: self.undo_of.clone(),
        }
    }
    fn check_policy(&self) -> Result<()> {
        if self.policy != POLICY
            || self.head.indexable().is_none()
            || self
                .baseline
                .as_ref()
                .is_some_and(|r| r.indexable().is_none())
            || self
                .output
                .as_ref()
                .is_some_and(|r| r.indexable().is_none())
            || (self.output.is_none() && self.undo_of.is_none())
        {
            return Err(Error::ProjectionDenied);
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Bound {
        endpoint: Endpoint,
        initial: Option<BodyRef>,
    },
    Planned {
        plan: Box<Plan>,
    },
    Prepared {
        plan_id: String,
        changed: bool,
    },
    ProjectionObserved {
        plan_id: String,
    },
    Rejected {
        plan_id: String,
        conflict_id: String,
        found: Option<BodyRef>,
        unreadable: bool,
    },
}

impl Step {
    pub(crate) fn finishes(&self, id: &str) -> bool {
        matches!(self,Self::ProjectionObserved{plan_id}|Self::Rejected{plan_id,..} if plan_id==id)
    }

    pub(crate) fn verify<K: KeyProvider>(&self, vault: &Vault<K>, scope: &str) -> Result<()> {
        let load = |body: &BodyRef, endpoint: Option<&Endpoint>| -> Result<()> {
            let snapshot = vault.snapshot(body)?;
            if snapshot.evidence.scope.as_deref() != Some(scope)
                || endpoint.is_some_and(|e| {
                    snapshot.source_id.as_str() != e.binding_id
                        || snapshot.evidence.root_id != e.root_id
                })
            {
                return Err(Error::ScopeMismatch);
            }
            Ok(())
        };
        match self {
            Self::Bound {
                endpoint,
                initial: Some(body),
            } => load(body, Some(endpoint))?,
            Self::Planned { plan } => {
                plan.check_policy()?;
                load(&plan.head, None)?;
                for body in plan.baseline.iter().chain(&plan.output) {
                    load(body, Some(&plan.endpoint))?;
                }
            }
            Self::Rejected {
                found: Some(body), ..
            } => load(body, None)?,
            _ => {}
        }
        Ok(())
    }

    fn decision(self) -> Decision {
        Decision::Projection(Box::new(self))
    }
}

fn bytes<K: KeyProvider>(vault: &Vault<K>, body: &Option<BodyRef>) -> Result<Option<Vec<u8>>> {
    body.as_ref().map(|b| vault.get(b)).transpose()
}
fn raw(input: &Option<SnapshotInput>) -> Option<&[u8]> {
    input.as_ref().map(|s| s.bytes.as_slice())
}

impl<K: KeyProvider> Store<'_, K> {
    pub fn projection_target(&self, id: &str) -> Result<Option<Target>> {
        Ok(self
            .db
            .query_row(
                "SELECT b.root_id,r.version FROM bindings b JOIN revisions r USING(memory_id)
             WHERE b.parent_id IS NOT NULL AND (b.binding_id=?1 OR b.binding_id IN
                (SELECT p.binding_id FROM plans p LEFT JOIN operations o USING(plan_id)
                 WHERE p.plan_id=?1 OR o.operation_id=?1))
             ORDER BY r.version DESC LIMIT 1",
                [id],
                |r| {
                    Ok(Target {
                        root_id: r.get(0)?,
                        version: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn bind(&mut self, memory: &str, root: &RegisteredRoot, path: &str) -> Result<String> {
        Binding::manager_owned(root, path)?;
        let summary = self.summary(memory)?;
        if summary.scope != project_scope(root.project()) {
            return Err(Error::ScopeMismatch);
        }
        let id = SourceId::derive(root.id(), Path::new(path))?
            .as_str()
            .to_owned();
        let endpoint = Endpoint {
            binding_id: id.clone(),
            root_id: root.id().into(),
            parent_id: file_ops::parent_id(root)?,
        };
        match log::binding(&self.db, &id) {
            Ok(b) if b.endpoint == endpoint && b.memory == memory => return Ok(id),
            Ok(_) => return Err(Error::ScopeMismatch),
            Err(Error::Missing) => {}
            Err(e) => return Err(e),
        }
        log::clear(&self.db, memory)?;
        let initial = endpoint
            .read(root)?
            .map(|s| self.vault.put(s))
            .transpose()?;
        let step = Step::Bound { endpoint, initial };
        let batch = DecisionBatch::scoped(&new_id()?, memory, &summary.scope, step.decision());
        self.commit_internal(Some(summary.version), batch)?;
        Ok(id)
    }

    pub fn plan(
        &mut self,
        binding_id: &str,
        version: u64,
        root: &RegisteredRoot,
    ) -> Result<PlanView> {
        self.preview(binding_id, version, root, None)
    }

    fn preview(
        &mut self,
        binding_id: &str,
        version: u64,
        root: &RegisteredRoot,
        undo: Option<(String, u64, Option<BodyRef>)>,
    ) -> Result<PlanView> {
        let b = log::binding(&self.db, binding_id)?;
        b.endpoint.check(root)?;
        log::clear(&self.db, &b.memory)?;
        let head = self.head(&b.memory)?.ok_or(Error::Missing)?;
        if head.version != version {
            return Err(Error::StaleVersion);
        }
        if head.body.indexable().is_none()
            || b.local.as_ref().is_some_and(|r| r.indexable().is_none())
        {
            return Err(Error::ProjectionDenied);
        }
        let scope = project_scope(root.project());
        let canonical = self.vault.snapshot(&head.body)?;
        if canonical.evidence.scope.as_ref() != Some(&scope) {
            return Err(Error::ScopeMismatch);
        }
        let current = b.endpoint.read(root)?;
        if raw(&current) != bytes(self.vault, &b.local)?.as_deref() {
            return Err(Error::StaleVersion);
        }
        let (undo_of, output) = if let Some((operation, position, backup)) = undo {
            if b.position != position {
                return Err(Error::StaleVersion);
            }
            (Some(operation), backup)
        } else {
            let rendered = adapter::render(
                &CanonicalRevision {
                    bytes: canonical.bytes,
                },
                &Binding::manager_owned(root, PATH)?,
            )?;
            let output = if raw(&current) == Some(rendered.bytes.as_slice()) {
                b.local.clone()
            } else {
                // Capture the expected target representation. No write occurs
                // here. After publication we require exact readback of it.
                let input = SnapshotInput::capture(
                    SourceId::stored(binding_id.into()),
                    SnapshotEvidence {
                        root_id: root.id().into(),
                        scope: Some(scope.clone()),
                        relative_path: PATH.into(),
                        harness: Harness::Claude,
                        rule_version: 1,
                        role: ResourceRole::ClaudeShared,
                    },
                    rendered.bytes,
                    false,
                )?;
                Some(self.vault.put(input)?)
            };
            (None, output)
        };
        let plan = Plan {
            plan_id: new_id()?,
            memory_id: b.memory,
            scope,
            version,
            head: head.body,
            endpoint: b.endpoint,
            watermark: b.position,
            baseline: b.local,
            output,
            policy: POLICY,
            correlation: b.correlation,
            undo_of,
        };
        plan.check_policy()?;
        let view = plan.view();
        let batch = DecisionBatch::scoped(
            &plan.plan_id,
            &plan.memory_id,
            &plan.scope,
            Step::Planned {
                plan: Box::new(plan.clone()),
            }
            .decision(),
        )
        .with_trace(&plan.correlation, &b.cause);
        self.commit_internal(Some(version), batch)?;
        Ok(view)
    }

    /// Inspect the exact planned bytes, including the backup for an undo. The
    /// CLI holds the registry read lock. Never render the unreviewed live file.
    pub fn projection_diff(&self, id: &str, root: &RegisteredRoot) -> Result<ProjectionDiff> {
        let state = Path::new(self.db.path().ok_or(Error::InvalidInput)?)
            .parent()
            .ok_or(Error::InvalidInput)?;
        let _capture = crate::collector::lock(state)?;
        let plan = log::load(&self.db, id)?;
        if log::operation(&self.db, id)?.is_some() {
            return Err(Error::StaleVersion);
        }
        plan.check_policy()?;
        log::validate(&self.db, &plan)?;
        self.check_preview(&plan.scope, &plan.memory_id, &plan.endpoint.binding_id)?;
        let text = |body: &BodyRef| -> Result<String> {
            let input = self.vault.snapshot(body)?;
            if crate::vault::requires_sealing(&input)
                || input.source_id.as_str() != plan.endpoint.binding_id
                || input.evidence.root_id != root.id()
                || input.evidence.scope.as_ref() != Some(&plan.scope)
                || input.evidence.role != ResourceRole::ClaudeShared
            {
                return Err(Error::ProjectionDenied);
            }
            String::from_utf8(input.bytes).map_err(|_| Error::InvalidInput)
        };
        let before = plan.baseline.as_ref().map(text).transpose()?;
        let after = plan.output.as_ref().map(text).transpose()?;
        if raw(&plan.endpoint.read(root)?) != before.as_deref().map(str::as_bytes) {
            return Err(Error::StaleVersion);
        }
        log::validate(&self.db, &plan)?;
        Ok(ProjectionDiff {
            plan: plan.view(),
            before,
            after,
        })
    }

    /// Restoration is a separate, explicitly applied plan. A subsequent local
    /// edit, confirmation or head change invalidates the old operation.
    pub fn undo(&mut self, operation: &str, root: &RegisteredRoot) -> Result<PlanView> {
        let id: String = self
            .db
            .query_row(
                "SELECT plan_id FROM operations WHERE operation_id=?1
             AND status='confirmed' AND changed=1",
                [operation],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Missing)?;
        let plan = log::load(&self.db, &id)?;
        let (_, receipt) = log::operation(&self.db, &id)?.ok_or(Error::Missing)?;
        if plan.operation_id() != operation {
            return Err(Error::InvalidInput);
        }
        self.preview(
            &plan.endpoint.binding_id,
            plan.version,
            root,
            Some((operation.into(), receipt.position, plan.baseline)),
        )
    }

    fn transition(&mut self, plan: &Plan, event: &str, cause: &str, step: Step) -> Result<()> {
        let batch = DecisionBatch::scoped(event, &plan.memory_id, &plan.scope, step.decision())
            .with_trace(&plan.correlation, cause);
        self.commit_internal(Some(plan.version), batch)?;
        Ok(())
    }

    fn read_for_apply(
        &mut self,
        plan: &Plan,
        root: &RegisteredRoot,
        prepared: bool,
    ) -> Result<Option<SnapshotInput>> {
        match plan.endpoint.read(root) {
            Err(Error::InventoryOnly) => self.reject(plan, None, prepared, true),
            result => result,
        }
    }

    fn reject<T>(
        &mut self,
        plan: &Plan,
        observed: Option<SnapshotInput>,
        prepared: bool,
        unreadable: bool,
    ) -> Result<T> {
        let found = observed.map(|s| self.vault.put(s)).transpose()?;
        let cause = if prepared {
            plan.operation_id()
        } else {
            plan.plan_id.clone()
        };
        self.transition(
            plan,
            &format!("reject-{}", plan.plan_id),
            &cause,
            Step::Rejected {
                plan_id: plan.plan_id.clone(),
                conflict_id: new_id()?,
                found,
                unreadable,
            },
        )?;
        Err(Error::StaleVersion)
    }

    /// Serialize physical writers across processes. SQLite also fences this
    /// memory from prepare through readback, including across process crashes.
    pub fn apply(&mut self, id: &str, root: &RegisteredRoot) -> Result<ProjectionReceipt> {
        self.apply_checked(id, root, false)
    }

    /// Interactive clients displaying a diff must recheck its disclosure
    /// policy under the writer lock. Bare apply also supports central merges
    /// without an individually exportable source.
    pub fn apply_exportable(
        &mut self,
        id: &str,
        root: &RegisteredRoot,
    ) -> Result<ProjectionReceipt> {
        self.apply_checked(id, root, true)
    }

    fn apply_checked(
        &mut self,
        id: &str,
        root: &RegisteredRoot,
        require_exportable: bool,
    ) -> Result<ProjectionReceipt> {
        let dir = Path::new(self.db.path().ok_or(Error::InvalidInput)?)
            .parent()
            .ok_or(Error::InvalidInput)?;
        let _capture = crate::collector::lock(dir)?;
        let operation = log::operation(&self.db, id)?;
        if operation.as_ref().is_none_or(|(s, _)| s != "confirmed") {
            let plan = log::load(&self.db, id)?;
            crate::collector::require_drained(&self.db, &plan.memory_id)?;
            if require_exportable && operation.is_none() {
                self.check_preview(&plan.scope, &plan.memory_id, &plan.endpoint.binding_id)?;
            }
        }
        self.recover_projection(id, root, None)
    }

    /// Capture and recovery hold the same state lock. Only the two states
    /// pinned by this exact plan can be consumed as echoes across a crash.
    pub(crate) fn is_projection_echo(
        &self,
        id: &str,
        source: &SourceId,
        sample: &crate::collector::Sample,
    ) -> Result<bool> {
        use crate::collector::Sample;
        let plan = log::load(&self.db, id)?;
        if plan.endpoint.binding_id != source.as_str() {
            return Err(Error::ScopeMismatch);
        }
        let observed = match sample {
            Sample::Present(body) => Some(self.vault.get(body)?),
            Sample::Missing => None,
            Sample::Unreadable => return Ok(false),
        };
        Ok(observed == bytes(self.vault, &plan.baseline)?
            || observed == bytes(self.vault, &plan.output)?)
    }

    pub(crate) fn recover_projection(
        &mut self,
        id: &str,
        root: &RegisteredRoot,
        drift: Option<crate::collector::Sample>,
    ) -> Result<ProjectionReceipt> {
        let path =
            Path::new(self.db.path().ok_or(Error::InvalidInput)?).with_file_name("projection.lock");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        lock.lock()?;
        let plan = log::load(&self.db, id)?;
        if plan.endpoint.root_id != root.id() {
            return Err(Error::ScopeMismatch);
        }
        let operation = log::operation(&self.db, id)?;
        if let Some((status, receipt)) = &operation {
            if status == "confirmed" {
                return Ok(receipt.clone());
            }
            if status != "prepared" {
                return Err(Error::StaleVersion);
            }
        }
        plan.endpoint.check(root)?;
        plan.check_policy()?;
        log::validate(&self.db, &plan)?;
        if let Some(drift) = drift {
            use crate::collector::Sample;
            let unreadable = matches!(drift, Sample::Unreadable);
            let found = match drift {
                Sample::Present(body) => {
                    let input = self.vault.snapshot(&body)?;
                    if input.source_id.as_str() != plan.endpoint.binding_id {
                        return Err(Error::ScopeMismatch);
                    }
                    Some(input)
                }
                _ => None,
            };
            return self.reject(&plan, found, true, unreadable);
        }
        let baseline = bytes(self.vault, &plan.baseline)?;
        let output = bytes(self.vault, &plan.output)?;
        let current = self.read_for_apply(&plan, root, operation.is_some())?;
        let changed = raw(&current) != output.as_deref();
        let op = plan.operation_id();
        if changed && raw(&current) != baseline.as_deref() {
            return self.reject(&plan, current, operation.is_some(), false);
        }
        if operation.is_none() {
            // The verified immutable baseline is also the durable backup.
            self.transition(
                &plan,
                &op,
                id,
                Step::Prepared {
                    plan_id: id.into(),
                    changed,
                },
            )?;
        } else if changed && operation.as_ref().is_some_and(|(_, r)| !r.changed) {
            return self.reject(&plan, current, true, false);
        }
        if changed {
            log::validate(&self.db, &plan)?;
            match file_ops::publish(
                root,
                &plan.endpoint.parent_id,
                baseline.as_deref(),
                output.as_deref(),
            ) {
                Ok(()) => {}
                Err(Error::StaleVersion) => {
                    let actual = self.read_for_apply(&plan, root, true)?;
                    if raw(&actual) != output.as_deref() {
                        return self.reject(&plan, actual, true, false);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        let actual = self.read_for_apply(&plan, root, true)?;
        if raw(&actual) != output.as_deref() {
            return self.reject(&plan, actual, true, false);
        }
        self.transition(
            &plan,
            &format!("observe-{id}"),
            &op,
            Step::ProjectionObserved { plan_id: id.into() },
        )?;
        Ok(log::operation(&self.db, id)?.ok_or(Error::Missing)?.1)
    }
}
