use qoredb_goals::GoalError;
use serde_json::Value;
use std::collections::BTreeMap;

use super::super::evidence::{ArmEvidence, EvidenceBundle};

mod after;
mod before;

pub(super) struct Obs {
    pub(super) value: Value,
    pub(super) metrics: BTreeMap<String, u64>,
    pub(super) flags: BTreeMap<String, bool>,
    pub(super) digests: BTreeMap<String, String>,
}

fn add(total: u64, value: u64, label: &str) -> Result<u64, GoalError> {
    total
        .checked_add(value)
        .ok_or_else(|| super::super::fail(format!("{label}: counter overflow")))
}

fn sum_array(value: &Value, label: &str) -> Result<u64, GoalError> {
    let mut total = 0u64;
    for item in super::super::evidence::array(value, label)? {
        total = add(total, super::super::evidence::number(item, label)?, label)?;
    }
    Ok(total)
}

fn metric(map: &mut BTreeMap<String, u64>, key: &str, value: u64) {
    map.insert(key.to_string(), value);
}

pub(super) fn before(
    name: &'static str,
    arm: &ArmEvidence,
    bundle: &EvidenceBundle,
) -> Result<Obs, GoalError> {
    before::run(name, arm, bundle)
}

pub(super) fn after(row: &Value, bundle: &EvidenceBundle) -> Result<Obs, GoalError> {
    after::run(row, bundle)
}
