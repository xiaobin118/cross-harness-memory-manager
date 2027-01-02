//! Pure turn routing and reviewed-card eligibility.
mod intent;

pub(crate) use intent::{profile_task, task};

fn topic_valid(topic: &str) -> bool {
    matches!(topic, "attention" | "react" | "events")
        || (topic.starts_with('#')
            && (2..=49).contains(&topic.len())
            && topic[1..]
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
}
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Card {
    pub(crate) project: String,
    pub(crate) memory_id: String,
    pub(crate) version: u64,
    pub(crate) kind: String,
    pub(crate) evidence: String,
    pub(crate) topics: Vec<String>,
    pub(crate) hint: String,
}

pub(crate) fn valid(cards: &[Card]) -> bool {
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
                && c.topics.iter().all(|t| topic_valid(t))
                && !c.hint.trim().is_empty()
                && c.hint.len() <= 384
                && !c.hint.contains(char::is_control)
        })
}

#[derive(Clone, Copy)]
pub(crate) enum Lookup<'a> {
    Suggest {
        topic: &'static str,
        explicit_style: bool,
    },
    Profile {
        topic: &'a str,
        explicit_style: bool,
    },
    Expand(&'a str),
}

/// Match owner and version before considering task relevance. An empty
/// allowlist denies every revision. Expansion still needs ticket and source
/// verification by the caller.
pub(crate) fn matches_card(
    card: &Card,
    owner: &str,
    approved: Option<&[(&str, u64, u8)]>,
    lookup: Lookup<'_>,
) -> bool {
    if card.project != owner
        || approved.is_some_and(|pins| {
            !pins
                .iter()
                .any(|&(id, version, _)| id == card.memory_id && version == card.version)
        })
    {
        return false;
    }
    match lookup {
        Lookup::Expand(_) => true,
        Lookup::Profile {
            topic,
            explicit_style,
        }
        | Lookup::Suggest {
            topic,
            explicit_style,
        } => {
            !(explicit_style && card.kind == "preference") && card.topics.iter().any(|t| t == topic)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Card {
        Card {
            project: "owner".into(),
            memory_id: "math".into(),
            version: 2,
            kind: "preference".into(),
            evidence: "user".into(),
            topics: vec!["attention".into(), "events".into()],
            hint: "中文讲解".into(),
        }
    }

    #[test]
    fn owner_and_exact_revision_are_required_for_both_lookups() {
        let card = card();
        let matching = [("math", 2, 0)];
        let unrelated = [("other", 2, 1), ("math", 1, 9)];
        for lookup in [
            Lookup::Suggest {
                topic: "attention",
                explicit_style: false,
            },
            Lookup::Expand("ticket"),
        ] {
            assert!(!matches_card(&card, "other", Some(&matching), lookup));
            assert!(!matches_card(&card, "owner", Some(&[]), lookup));
            assert!(!matches_card(&card, "owner", Some(&unrelated), lookup));
            assert!(matches_card(&card, "owner", Some(&matching), lookup));
            assert!(matches_card(&card, "owner", None, lookup));
        }
    }

    #[test]
    fn explicit_style_suppresses_only_preferences_and_topics_are_alternatives() {
        let suggest = |topic, explicit_style| Lookup::Suggest {
            topic,
            explicit_style,
        };
        let mut card = card();
        assert!(matches_card(&card, "owner", None, suggest("events", false)));
        assert!(!matches_card(&card, "owner", None, suggest("react", false)));
        assert!(!matches_card(&card, "owner", None, suggest("events", true)));
        card.kind = "knowledge".into();
        assert!(matches_card(&card, "owner", None, suggest("events", true)));
    }

    #[test]
    fn reviewed_card_shape_and_preference_evidence_remain_strict() {
        let mut card = card();
        let encoded = serde_json::to_string(&card).unwrap();
        assert_eq!(
            encoded,
            r#"{"project":"owner","memory_id":"math","version":2,"kind":"preference","evidence":"user","topics":["attention","events"],"hint":"中文讲解"}"#
        );
        assert!(valid(std::slice::from_ref(&card)));
        card.evidence = "inferred".into();
        assert!(!valid(&[card]));
    }
}
