//! Untrusted local observations, independent of signed usage and ranking.
use crate::{Error, Result, model::Harness};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub consumer: Harness,
    pub status: Status,
    pub items: Vec<Delivered>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Ok,
    NoMatch,
    Unmapped,
    Ambiguous,
    Restricted,
    StaleVersion,
    CaptureNotClean,
    BudgetExceeded,
    Unavailable,
    InvalidConfig,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Project,
    Global,
}
#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Hint,
    Body,
    Checklist,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Delivered {
    pub memory_id: String,
    pub source_id: String,
    pub version: u64,
    pub harness: Harness,
    pub scope: Scope,
    pub level: Level,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Verdict {
    Matched,
    Contradicted,
    Unknown,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Finding {
    memory_id: String,
    source_id: String,
    version: u64,
    verdict: Verdict,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Accepted,
    Mismatch,
    Failed,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Assessment {
    observed: bool,
    adoption: Vec<Finding>,
    outcome: Outcome,
    attempts: u8,
}

fn hex(id: &str, size: usize) -> bool {
    id.len() == size && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Capture {
    pub(crate) fn validate(&self) -> Result<()> {
        let mut seen = HashSet::new();
        if (self.status == Status::Ok) == self.items.is_empty()
            || self.items.len() > 5
            || self.items.iter().any(|i| {
                !hex(&i.memory_id, 32)
                    || !hex(&i.source_id, 64)
                    || !(1..=9_007_199_254_740_991).contains(&i.version)
                    || !seen.insert(&i.memory_id)
                    || (self.consumer != Harness::Codex && i.level == Level::Checklist)
            })
        {
            return Err(Error::InvalidInput);
        }
        Ok(())
    }
}

impl Assessment {
    pub(crate) fn validate(&self, capture: &Capture) -> Result<()> {
        if !(1..=2).contains(&self.attempts) || self.observed == self.adoption.is_empty() {
            return Err(Error::InvalidInput);
        }
        if !self.observed {
            return Ok(());
        }
        let mut expected: HashSet<_> = capture
            .items
            .iter()
            .map(|i| (&i.memory_id, &i.source_id, i.version))
            .collect();
        for f in &self.adoption {
            if !expected.remove(&(&f.memory_id, &f.source_id, f.version))
                || (self.outcome == Outcome::Failed && f.verdict != Verdict::Unknown)
            {
                return Err(Error::InvalidInput);
            }
        }
        if !expected.is_empty() {
            return Err(Error::InvalidInput);
        }
        Ok(())
    }
}
