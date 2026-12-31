//! Opt-in, owner-reviewed annotations. No text from an imported topic can
//! register itself as a hint, change a grant or select a tool.
mod intent;
mod review;
#[cfg(test)]
mod route_tests;
mod source;

use super::{Item, Report};
use crate::model::{Harness, SourceId, identity};
use crate::{Result, store::ContextItem};
pub(super) use intent::task;
use serde::{Deserialize, Serialize};
pub(super) use source::route;
use std::{collections::HashSet, path::Path};

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Card {
    project: String,
    memory_id: String,
    version: u64,
    kind: String,
    evidence: String,
    topics: Vec<String>,
    hint: String,
}

pub(super) fn valid(cards: &[Card]) -> bool {
    let mut seen = HashSet::new();
    cards.len() <= 64
        && cards.iter().all(|c| {
            !c.project.trim().is_empty()
                && !c.memory_id.trim().is_empty()
                && c.version > 0
                && seen.insert(&c.memory_id)
                && matches!(
                    c.kind.as_str(),
                    "knowledge" | "progress" | "preference" | "experience" | "background"
                )
                && matches!(c.evidence.as_str(), "user" | "practice" | "inferred")
                && (c.kind != "preference" || c.evidence == "user")
                && !c.topics.is_empty()
                && c.topics
                    .iter()
                    .all(|t| matches!(t.as_str(), "attention" | "react" | "events"))
                && !c.hint.trim().is_empty()
                && c.hint.len() <= 384
                && !c.hint.contains(char::is_control)
        })
}

#[derive(Serialize)]
pub(super) struct Hint {
    scope: &'static str,
    memory_id: String,
    version: u64,
    harness: Harness,
    source_id: SourceId,
    kind: String,
    evidence: String,
    hint: String,
    ticket: String,
}

#[derive(Clone, Copy)]
pub(super) enum Lookup<'a> {
    Suggest {
        topic: &'static str,
        explicit_style: bool,
    },
    Expand(&'a str),
}

pub(super) struct Route<'a> {
    pub cards: &'a [Card],
    pub project: &'a str,
    pub owner: &'a str,
    pub cwd: &'a Path,
    pub approved: Option<&'a [(&'a str, u64, u8)]>,
    pub lookup: Lookup<'a>,
    pub max_items: usize,
}

// Only the storage adapter calls this with a canonical workspace and a
// verifier bound to the current read locks. Never prefetch all the cards.
fn deliver(
    route: Route<'_>,
    report: &mut Report,
    mut verify: impl FnMut(&Card) -> Result<Option<ContextItem>>,
) -> Result<()> {
    let scope = if route.owner == route.project {
        "project"
    } else {
        "global"
    };
    for card in route.cards {
        if card.project != route.owner
            || route.approved.is_some_and(|pins| {
                !pins
                    .iter()
                    .any(|&(id, v, _)| id == card.memory_id && v == card.version)
            })
        {
            continue;
        }
        if let Lookup::Suggest {
            topic,
            explicit_style,
        } = route.lookup
            && ((explicit_style && card.kind == "preference")
                || !card.topics.iter().any(|t| t == topic))
        {
            continue;
        }
        // Legacy, manually written configuration may predate card review.
        if crate::vault::has_sensitive_marker(card.hint.as_bytes()) {
            continue;
        }
        // This is a lookup key, never a capability. The prefix avoids
        // opening unrelated snapshots for an expansion request.
        let key = identity(("codex-v1", route.cwd, route.project, card))?;
        if let Lookup::Expand(t) = route.lookup
            && !t.starts_with(&key[..16])
        {
            continue;
        }
        let Some(item) = verify(card)? else {
            continue;
        };
        let snapshot = identity((&key, &item.source_id, &item.binding_snapshot))?;
        let ticket = format!("{}{}", &key[..16], &snapshot[..16]);
        if let Lookup::Expand(expected) = route.lookup {
            if ticket == expected {
                report.items.push(Item::Full { scope, item });
                break;
            }
            continue;
        }
        if report.items.len() == route.max_items {
            report.truncated = true;
            break;
        }
        report.items.push(Item::Hint(Hint {
            scope,
            memory_id: item.memory_id,
            version: item.version,
            source_id: item.source_id,
            harness: item.harness,
            kind: card.kind.clone(),
            evidence: card.evidence.clone(),
            hint: card.hint.clone(),
            ticket,
        }));
    }
    Ok(())
}
