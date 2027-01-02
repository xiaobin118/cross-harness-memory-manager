//! Validate recall requests and select one retrieval strategy per mapped task.
use crate::domain::Plan;
use crate::domain::routing::{Lookup, task};
use crate::store::recall::{Report, collect};
use crate::{Error, Result};
use std::path::Path;

#[derive(Clone, Copy)]
pub enum RecallRequest<'a> {
    Full(&'a str),
    Profile(&'a str),
    LayeredCodex(&'a str),
    ExpandCodex(&'a str),
}

pub(crate) fn plan(request: RecallRequest<'_>) -> Option<Plan<'_>> {
    Some(match request {
        RecallRequest::Full(query) => Plan::Full(query.trim()),
        RecallRequest::Profile(query) => {
            let (topic, explicit_style) = crate::domain::routing::profile_task(query)?;
            Plan::Layered(Lookup::Profile {
                topic,
                explicit_style,
            })
        }
        RecallRequest::ExpandCodex(ticket) => Plan::Layered(Lookup::Expand(ticket)),
        RecallRequest::LayeredCodex(query) => {
            let (topic, explicit_style) = task(query)?;
            Plan::Layered(Lookup::Suggest {
                topic,
                explicit_style,
            })
        }
    })
}

pub fn recall(
    state: &Path,
    cwd: &Path,
    query: &str,
    max_items: usize,
    max_bytes: usize,
) -> Result<Vec<u8>> {
    recall_request(state, cwd, RecallRequest::Full(query), max_items, max_bytes)
}

pub fn recall_request(
    state: &Path,
    cwd: &Path,
    request: RecallRequest<'_>,
    max_items: usize,
    max_bytes: usize,
) -> Result<Vec<u8>> {
    let query = match request {
        RecallRequest::Profile(q)
        | RecallRequest::Full(q)
        | RecallRequest::LayeredCodex(q)
        | RecallRequest::ExpandCodex(q) => q,
    };
    if query.len() > 16384
        || query.contains('\0')
        || query.trim().is_empty()
        || !(1..=32).contains(&max_items)
        || !(1..=262144).contains(&max_bytes)
    {
        return Err(Error::InvalidInput);
    }
    let report = match collect(state, cwd, || plan(request), max_items, max_bytes) {
        Ok(report) => report,
        Err(Error::Json(_) | Error::InvalidInput | Error::UnsafePath) => {
            Report::empty("invalid-config")
        }
        Err(Error::CaptureNotClean) => Report::empty("capture-not-clean"),
        Err(Error::StaleVersion | Error::Missing) => Report::empty("stale-version"),
        Err(_) => Report::empty("unavailable"),
    };
    report.render(max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_requests_fail_before_workspace_resolution() {
        let path = Path::new(".");
        let oversized = "界".repeat(5462);
        for text in ["", " \t\n", "a\0b", oversized.as_str()] {
            for request in [
                RecallRequest::Full(text),
                RecallRequest::LayeredCodex(text),
                RecallRequest::ExpandCodex(text),
            ] {
                assert!(matches!(
                    recall_request(path, path, request, 1, 1024),
                    Err(Error::InvalidInput)
                ));
            }
        }
        for (items, bytes) in [(0, 1024), (33, 1024), (1, 0), (1, 262145)] {
            assert!(matches!(
                recall(path, path, "React", items, bytes),
                Err(Error::InvalidInput)
            ));
        }
    }

    #[test]
    fn unmapped_intent_never_falls_back_to_full_search() {
        assert!(plan(RecallRequest::LayeredCodex("Plan a picnic")).is_none());
        assert!(plan(RecallRequest::LayeredCodex("禁用记忆，调试 React")).is_none());
        assert!(matches!(
            plan(RecallRequest::LayeredCodex("调试 React 故障")),
            Some(Plan::Layered(Lookup::Suggest { .. }))
        ));
        assert!(matches!(
            plan(RecallRequest::Full(" React ")),
            Some(Plan::Full("React"))
        ));
        assert!(matches!(
            plan(RecallRequest::ExpandCodex(" ticket ")),
            Some(Plan::Layered(Lookup::Expand(" ticket ")))
        ));
    }

    #[test]
    fn invalid_state_precedes_no_match_and_exposes_no_query() {
        let path = Path::new(".");
        let bytes = recall_request(
            path,
            path,
            RecallRequest::LayeredCodex("Plan a picnic"),
            32,
            262144,
        )
        .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(report["status"], "invalid-config");
        assert_eq!(report["items"], serde_json::json!([]));
        assert!(!String::from_utf8(bytes).unwrap().contains("picnic"));
    }
}
