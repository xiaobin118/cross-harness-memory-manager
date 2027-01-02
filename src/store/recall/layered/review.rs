//! Owner-side card management. A review token pins the proposed change,
//! existing routing policy and source snapshot. Hint sharing requires a separate explicit edit.
use super::{Card, identity, source::verified_source, valid};
use crate::{
    Error, Result,
    keys::KeyProvider,
    store::{
        ContextItem, Store, diagnose,
        recall::{Routes, existing_lock},
    },
    vault::has_sensitive_marker,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Edit {
    Set {
        memory_id: String,
        version: u64,
        kind: String,
        evidence: String,
        topics: Vec<String>,
        hint: String,
    },
    Share {
        memory_id: String,
        version: u64,
        target: String,
    },
    Unshare {
        memory_id: String,
        version: u64,
        target: String,
    },
    Remove {
        memory_id: String,
        version: u64,
    },
}

impl Card {
    pub(in crate::store::recall) fn shared(&self, routes: &Routes) -> bool {
        routes.global.iter().any(|g| {
            g.project == self.project && g.memory_id == self.memory_id && g.version == self.version
        })
    }

    // This is management metadata from the owner's configuration, including
    // stale entries so that revocation never depends on a readable snapshot.
    pub(in crate::store::recall) fn metadata(&self, routes: &Routes) -> Value {
        let targets: Vec<_> = routes
            .profile_grants
            .iter()
            .filter(|g| g.matches(self, &g.target))
            .map(|g| &g.target)
            .collect();
        json!({"targets":targets,"memory_id": self.memory_id, "version": self.version, "kind": self.kind,
            "evidence": self.evidence, "topics": self.topics, "global": self.shared(routes)})
    }
}

impl<K: KeyProvider> Store<'_, K> {
    fn reviewed_source(&self, card: &Card) -> Result<ContextItem> {
        if has_sensitive_marker(card.hint.as_bytes()) {
            return Err(Error::InvalidInput);
        }
        verified_source(self, card)?.ok_or(Error::ProjectionDenied)
    }

    pub fn show_card(&self, project: &str, selection: &str) -> Result<Value> {
        let (id, v) = selection.split_once('@').ok_or(Error::InvalidInput)?;
        let version: u64 = v.parse().map_err(|_| Error::InvalidInput)?;
        let state = diagnose::state(&self.db)?;
        let registry = existing_lock(state, "roots.lock")?;
        registry.lock_shared()?;
        let capture = existing_lock(state, "ingress.lock")?;
        capture.lock_shared()?;
        let routes = Routes::load(state)?;
        let card = routes
            .codex_cards
            .iter()
            .find(|c| c.project == project && c.memory_id == id && c.version == version)
            .ok_or(Error::Missing)?;
        let item = self.reviewed_source(card)?;
        if routes != Routes::load(state)? {
            return Err(Error::PolicyChanged);
        }
        Ok(
            json!({"card":card, "source_id":item.source_id,"harness":item.harness,
            "global":card.shared(&routes)}),
        )
    }

    pub fn review_cards(
        &self,
        project: &str,
        input: Option<&[u8]>,
        apply: Option<&str>,
    ) -> Result<Value> {
        let state = diagnose::state(&self.db)?;
        let lock = existing_lock(state, "roots.lock")?;
        if apply.is_some() {
            lock.lock()?;
        } else {
            lock.lock_shared()?;
        }
        let (mut routes, policy_token) = Routes::for_edit(state, project)?;
        let Some(bytes) = input else {
            if apply.is_some() {
                return Err(Error::InvalidInput);
            }
            let items: Vec<_> = routes
                .codex_cards
                .iter()
                .filter(|c| c.project == project)
                .map(|c| c.metadata(&routes))
                .collect();
            return Ok(json!({"items":items,"mapped":routes.mapped(project)}));
        };
        if bytes.len() > 4096 || project.trim().is_empty() {
            return Err(Error::InvalidInput);
        }
        let edit: Edit = serde_json::from_slice(bytes)?;
        let sharing = matches!(&edit, Edit::Share { .. });
        let (id, version, proposal, target) = match edit {
            Edit::Set {
                memory_id,
                version,
                kind,
                evidence,
                topics,
                hint,
            } => {
                let card = Card {
                    project: project.to_owned(),
                    memory_id: memory_id.clone(),
                    version,
                    kind,
                    evidence,
                    topics,
                    hint,
                };
                if !valid(std::slice::from_ref(&card)) {
                    return Err(Error::InvalidInput);
                }
                (memory_id, version, Some(card), None)
            }
            Edit::Remove { memory_id, version } => (memory_id, version, None, None),
            Edit::Share {
                memory_id,
                version,
                target,
            }
            | Edit::Unshare {
                memory_id,
                version,
                target,
            } => (memory_id, version, None, Some(target)),
        };
        let index = routes
            .codex_cards
            .iter()
            .position(|c| c.project == project && c.memory_id == id);
        let previous = index.map(|i| &routes.codex_cards[i]);
        let before = previous.map(|c| c.metadata(&routes));
        let capture = existing_lock(state, "ingress.lock")?;
        capture.lock_shared()?;
        let (source, global) = if let Some(target) = target {
            let card = previous.ok_or(Error::Missing)?;
            if card.version != version {
                return Err(Error::StaleVersion);
            }
            let shared = card.shared(&routes);
            let prior = routes
                .profile_grants
                .iter()
                .position(|g| g.matches(card, &target));
            if sharing {
                if shared
                    || !routes.mapped(&target)
                    || target == project
                    || prior.is_some()
                    || routes.profile_grants.len() >= 256
                {
                    return Err(Error::InvalidInput);
                }
                let item = self.reviewed_source(card)?;
                let digest = super::super::ProfileGrant::fingerprint(card, &target, &item)?;
                routes.profile_grants.push(super::super::ProfileGrant {
                    pin: super::super::Grant {
                        project: project.into(),
                        memory_id: id.clone(),
                        version,
                    },
                    target,
                    digest,
                });
                (Some(item), false)
            } else {
                routes.profile_grants.remove(prior.ok_or(Error::Missing)?);
                (None, shared)
            }
        } else if let Some(card) = proposal {
            let item = self.reviewed_source(&card)?;
            let shared = card.shared(&routes);
            if let Some(i) = index {
                if card == routes.codex_cards[i] {
                    return Err(Error::InvalidInput);
                }
                routes.codex_cards[i] = card;
            } else {
                routes.codex_cards.push(card);
            }
            if !valid(&routes.codex_cards) {
                return Err(Error::InvalidInput);
            }
            (Some(item), shared)
        } else {
            let i = index.ok_or(Error::Missing)?;
            if routes.codex_cards[i].version != version {
                return Err(Error::StaleVersion);
            }
            let shared = routes.codex_cards[i].shared(&routes);
            routes.codex_cards.remove(i);
            (None, shared)
        };
        // Editing or removing a hint never transfers consent to its replacement.
        if !sharing && (source.is_some() || !routes.codex_cards.iter().any(|c| c.memory_id == id)) {
            routes
                .profile_grants
                .retain(|g| g.pin.memory_id != id || g.pin.project != project);
        }
        // Include the entire normalized result, not just the memory ID. Both
        // policy edits and a same-version rebind invalidate a pending approval.
        routes.encoded()?;
        let fingerprint = source.as_ref().map(|i| (&i.source_id, &i.binding_snapshot));
        let token = identity(("card-review-v1", state, &policy_token, &routes, fingerprint))?;
        if let Some(expected) = apply {
            if token != expected {
                return Err(Error::PolicyChanged);
            }
            routes.save(state, project, &policy_token)?;
        }
        let after = routes
            .codex_cards
            .iter()
            .find(|c| c.project == project && c.memory_id == id);
        Ok(
            json!({"applied":apply.is_some(),"token":token,"before":before,"after":after,
            "global":global,"mapped":routes.mapped(project),
            "source_id":source.as_ref().map(|i| &i.source_id),
            "harness":source.as_ref().map(|i| i.harness)}),
        )
    }
}
