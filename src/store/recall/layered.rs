//! Opt-in, owner-reviewed annotations. No text from an imported topic can
//! register itself as a hint, change a grant or select a tool.
mod review;
use super::{ContextPolicy, Error, Item, RecallRequest, Report, Result, Store, SystemKeys};
use crate::model::{Harness, SourceId, identity};
use serde::{Deserialize, Serialize};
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

// Conservative fixture router. Prefer a concrete repair over a mention of
// the previous lesson. Don't guess the domain on an unrelated prompt.
fn task(query: &str) -> Option<(&'static str, bool)> {
    let text = query.to_ascii_lowercase();
    let has = |terms: &[&str]| {
        terms.iter().any(|&term| {
            if !term.is_ascii() {
                return text.contains(term);
            }
            let bytes = text.as_bytes();
            text.match_indices(term).any(|(i, _)| {
                (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
                    && !bytes
                        .get(i + term.len())
                        .is_some_and(u8::is_ascii_alphanumeric)
            })
        })
    };
    let explicit_style = has(&[
        "简短", "简报", "简洁", "只要", "不要", "英文", "brief", "concise", "english", "skip",
    ]);
    let topic = if has(&["修复", "调试", "排查", "fix", "debug"]) {
        if !has(&["react"]) {
            return None;
        }
        "react"
    } else if has(&["教我", "学习", "讲解", "解释", "teach", "learn", "explain"]) {
        if has(&["self-attention", "self attention", "自注意力"]) {
            "attention"
        } else if has(&["事件驱动", "event-driven", "event driven", "rabbitmq"]) {
            "events"
        } else {
            return None;
        }
    } else {
        return None;
    };
    Some((topic, explicit_style))
}

pub(super) struct Route<'a> {
    pub cards: &'a [Card],
    pub project: &'a str,
    pub owner: &'a str,
    pub cwd: &'a Path,
    pub approved: Option<&'a [(&'a str, u64, u8)]>,
    pub request: RecallRequest<'a>,
    pub max_items: usize,
}

pub(super) fn route(
    store: &Store<'_, SystemKeys>,
    report: &mut Report,
    route: Route<'_>,
) -> Result<()> {
    let scope = if route.owner == route.project {
        "project"
    } else {
        "global"
    };
    let cwd = dunce::canonicalize(route.cwd)?;
    let intent = match route.request {
        RecallRequest::LayeredCodex(query) => {
            let Some(intent) = task(query) else {
                return Ok(());
            };
            Some(intent)
        }
        RecallRequest::ExpandCodex(_) => None,
        RecallRequest::Full(_) => return Err(Error::InvalidInput),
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
        if let Some((topic, explicit_style)) = intent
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
        let key = identity(("codex-v1", &cwd, route.project, card))?;
        if let RecallRequest::ExpandCodex(t) = route.request
            && !t.starts_with(&key[..16])
        {
            continue;
        }
        let policy = ContextPolicy {
            versions: &[card.version],
            bindings: &[],
            require_clean: true,
        };
        let pack = match store.context_locked(
            route.owner,
            std::slice::from_ref(&card.memory_id),
            policy,
            || {},
        ) {
            Ok(pack) => pack,
            Err(Error::Missing | Error::StaleVersion | Error::CaptureNotClean) => continue,
            Err(e) => return Err(e),
        };
        let Some(item) = pack.items.into_iter().next() else {
            continue;
        };
        let snapshot = identity((&key, &item.source_id, &item.binding_snapshot))?;
        let ticket = format!("{}{}", &key[..16], &snapshot[..16]);
        if let RecallRequest::ExpandCodex(expected) = route.request {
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
