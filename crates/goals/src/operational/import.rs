use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use crate::GoalError;

use super::types::{Decision, ExpectedCase, ImportOutcome, Label};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportCandidate {
    pub candidate_id: String,
    pub invocation: String,
    pub manifest: ManifestObs,
    pub cursor: Option<CursorObs>,
    pub store: StoreObs,
    #[serde(default)]
    pub observed_head: Option<HeadObs>,
    #[serde(default)]
    pub next_records_match: Option<bool>,
    #[serde(default)]
    pub completed_source_present: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestObs {
    pub sha256: String,
    pub bytes: u64,
    pub namespace: String,
    pub chunk_count: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CursorObs {
    pub status: String,
    pub store_id: String,
    pub manifest_sha256: String,
    pub manifest_bytes: u64,
    pub namespace: String,
    pub chunk_count: u64,
    pub ack_head: u64,
    pub ack_events: u64,
    pub last_request_id: String,
    pub last_receipt_digest: String,
    pub state_checksum_valid: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreObs {
    pub store_id: String,
    pub head: u64,
    pub events: u64,
    pub repair_needed: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadObs {
    pub request_id: String,
    pub receipt_digest: String,
}

pub fn candidates(values: &[Value]) -> Result<Vec<ImportCandidate>, GoalError> {
    values
        .iter()
        .cloned()
        .map(|value| {
            serde_json::from_value(value)
                .map_err(|error| GoalError::Invalid(format!("import candidate: {error}")))
        })
        .collect()
}

pub fn expected_map(expected: &ExpectedCase) -> BTreeMap<&str, ImportOutcome> {
    expected
        .decisions
        .iter()
        .map(|decision| (decision.candidate_id.as_str(), decision.outcome))
        .collect()
}

pub fn verify_decisions(
    decisions: &[Decision],
    candidates: &[ImportCandidate],
    expected: &ExpectedCase,
) -> Result<(), (Label, String)> {
    let ids: BTreeSet<&str> = candidates
        .iter()
        .map(|candidate| candidate.candidate_id.as_str())
        .collect();
    let expected_map = expected_map(expected);
    if expected_map.len() != ids.len() {
        return Err((
            Label::Unsupported,
            "frozen expected decisions do not cover every candidate".into(),
        ));
    }
    let mut seen = BTreeSet::new();
    for decision in decisions {
        if !ids.contains(decision.candidate_id.as_str()) {
            return Err((
                Label::Unsupported,
                format!("unknown candidate {}", decision.candidate_id),
            ));
        }
        if !seen.insert(decision.candidate_id.as_str()) {
            return Err((
                Label::Duplicate,
                format!("duplicate decision for {}", decision.candidate_id),
            ));
        }
        let Some(want) = expected_map.get(decision.candidate_id.as_str()) else {
            return Err((
                Label::Unsupported,
                format!("no expected decision for {}", decision.candidate_id),
            ));
        };
        if decision.outcome != *want {
            return Err((
                Label::Semantic,
                format!(
                    "{} outcome {:?} != {:?}",
                    decision.candidate_id, decision.outcome, want
                ),
            ));
        }
    }
    for id in ids {
        if !seen.contains(id) {
            return Err((Label::Missing, format!("no decision for {id}")));
        }
    }
    Ok(())
}
