//! Storage boundary for owner review and layered retrieval. The caller holds
//! the registry and capture locks for the entire operation.
use super::{Card, Report, Route, deliver};
use crate::{
    Error, Result,
    keys::KeyProvider,
    store::{ContextItem, ContextPolicy, Store},
};

pub(super) fn verified_source<K: KeyProvider>(
    store: &Store<'_, K>,
    card: &Card,
) -> Result<Option<ContextItem>> {
    let policy = ContextPolicy {
        versions: &[card.version],
        bindings: &[],
        require_clean: true,
    };
    let pack = store.context_locked(
        &card.project,
        std::slice::from_ref(&card.memory_id),
        policy,
        || {},
    )?;
    Ok(pack.items.into_iter().next())
}

pub(in crate::store::recall) fn route<K: KeyProvider>(
    store: &Store<'_, K>,
    report: &mut Report,
    config: &super::super::Routes,
    route: Route<'_>,
) -> Result<()> {
    let cwd = dunce::canonicalize(route.cwd)?;
    let target = route.project;
    deliver(Route { cwd: &cwd, ..route }, report, |card| {
        // A stale or dirty card is invisible in a hook. For an explicit
        // owner edit the same failure must be returned to the reviewer.
        match verified_source(store, card) {
            Err(Error::Missing | Error::StaleVersion | Error::CaptureNotClean) => Ok(None),
            Ok(Some(item)) if card.project != target && !card.shared(config) => {
                let digest = super::super::ProfileGrant::fingerprint(card, target, &item)?;
                Ok(config
                    .profile_grants
                    .iter()
                    .any(|g| g.matches(card, target) && g.digest == digest)
                    .then_some(item))
            }
            other => other,
        }
    })
}
