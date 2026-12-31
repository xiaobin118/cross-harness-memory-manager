//! Verify selection and ticket handling without a filesystem, database or keys.
use super::*;
use crate::Error;
use serde_json::json;

fn card(id: &str) -> Card {
    Card {
        project: "owner".into(),
        memory_id: id.into(),
        version: 2,
        kind: "knowledge".into(),
        evidence: "user".into(),
        topics: vec!["attention".into()],
        hint: format!("hint-{id}"),
    }
}

fn suggest(cards: &[Card]) -> Route<'_> {
    Route {
        cards,
        project: "owner",
        owner: "owner",
        cwd: Path::new("workspace"),
        approved: None,
        max_items: 5,
        lookup: Lookup::Suggest {
            topic: "attention",
            explicit_style: true,
        },
    }
}

fn item(card: &Card) -> ContextItem {
    ContextItem {
        memory_id: card.memory_id.clone(),
        version: card.version,
        harness: Harness::Dsh,
        source_id: SourceId::stored("src".into()),
        binding_snapshot: "v1".into(),
        capture_warnings: vec![],
        rule_version: 1,
        observed_at: 1,
        status: "current",
        body: "ordinary snapshot".into(),
    }
}

#[test]
fn check_scope_version_style_and_legacy_markers_before_reading() {
    let cards = [
        Card {
            project: "elsewhere".into(),
            ..card("foreign")
        },
        card("unapproved"),
        card("stale"),
        Card {
            kind: "preference".into(),
            ..card("style")
        },
        Card {
            topics: vec!["react".into()],
            ..card("topic")
        },
        Card {
            hint: "api_key=fixture".into(),
            ..card("legacy")
        },
        card("allowed"),
    ];
    let pins = [
        ("foreign", 2, 0),
        ("stale", 1, 0),
        ("style", 2, 0),
        ("topic", 2, 0),
        ("legacy", 2, 0),
        ("allowed", 2, 0),
    ];
    let mut report = Report::empty("no-match");
    let route = Route {
        project: "consumer",
        approved: Some(&pins),
        ..suggest(&cards)
    };
    deliver(route, &mut report, |c| {
        assert_eq!(c.memory_id, "allowed");
        Ok(Some(item(c)))
    })
    .unwrap();
    let [Item::Hint(hint)] = &report.items[..] else {
        panic!("one visible hint")
    };
    assert_eq!(
        serde_json::to_value(hint).unwrap(),
        json!({
            "scope":"global","memory_id":"allowed","version":2,"source_id":"src",
            "harness":"dsh","kind":"knowledge","evidence":"user","hint":"hint-allowed",
            "ticket":hint.ticket,
        })
    );
}

#[test]
fn truncate_only_on_the_next_verified_item_and_stop_reading() {
    let cards = [card("first"), card("hidden"), card("next"), card("last")];
    for count in [2, 4] {
        let mut report = Report::empty("no-match");
        let route = Route {
            max_items: 1,
            ..suggest(&cards[..count])
        };
        let mut reads = vec![];
        deliver(route, &mut report, |c| {
            reads.push(c.memory_id.clone());
            Ok((c.memory_id != "hidden").then(|| item(c)))
        })
        .unwrap();
        assert_eq!(reads, ["first", "hidden", "next"][..count.min(3)]);
        assert_eq!(report.truncated, count > 2);
        assert!(matches!(&report.items[..],[Item::Hint(h)] if h.memory_id=="first"));
    }
}

#[test]
fn expansion_skips_other_sources_and_rechecks_the_binding() {
    let cards = [card("before"), card("requested"), card("after")];
    let mut hints = Report::empty("no-match");
    deliver(suggest(&cards), &mut hints, |c| Ok(Some(item(c)))).unwrap();
    let Item::Hint(hint) = &hints.items[1] else {
        panic!("expected hint")
    };
    for binding in ["v1", "rebound"] {
        let route = Route {
            lookup: Lookup::Expand(&hint.ticket),
            ..suggest(&cards)
        };
        let mut result = Report::empty("no-match");
        let mut reads = 0;
        deliver(route, &mut result, |c| {
            assert_eq!(c.memory_id, "requested");
            reads += 1;
            Ok(Some(ContextItem {
                binding_snapshot: binding.into(),
                ..item(c)
            }))
        })
        .unwrap();
        assert_eq!(reads, 1);
        if binding == "v1" {
            assert!(
                matches!(&result.items[..],[Item::Full {scope:"project",item}] if item.memory_id=="requested")
            );
        } else {
            assert!(result.items.is_empty());
        }
    }
}

#[test]
fn an_unexpected_source_failure_aborts_the_lookup() {
    let mut report = Report::empty("no-match");
    let result = deliver(suggest(&[card("error"), card("later")]), &mut report, |c| {
        assert_eq!(c.memory_id, "error");
        Err(Error::Unstable)
    });
    assert!(matches!(result, Err(Error::Unstable)));
}
