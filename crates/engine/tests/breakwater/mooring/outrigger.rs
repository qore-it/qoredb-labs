//! Independent post-panel audit for the one-outstanding recovery sync study.
#[path = "outrigger/evidence.rs"]
mod evidence;
#[cfg(test)]
#[path = "outrigger/tests.rs"]
mod tests;
#[path = "outrigger/verdict.rs"]
mod verdict;

use super::{basin, fairway, scratch};
use serde_json::Value;

pub(super) const PLAN: &[u8] = include_bytes!("../../../../../docs/research/outrigger-protocol.md");
pub(super) const POLICIES: [&str; 16] = [
    "Deferred", "End", "Overlap", "Serial", // off
    "Serial", "Overlap", "End", "Deferred", // on
    "Deferred", "End", "Overlap", "Serial", // on
    "Serial", "Overlap", "End", "Deferred", // off
];
pub(super) const BUSY: [bool; 16] = [
    false, false, false, false, true, true, true, true, true, true, true, true, false, false,
    false, false,
];
pub(super) const CHECKED_ARM: usize = 5;

pub(super) fn mode(policy: &str) -> &'static str {
    if policy == "Deferred" {
        "Alone"
    } else {
        "Paced"
    }
}

pub(super) fn arm(block: usize, policy: &str) -> usize {
    let order = if block.is_multiple_of(2) {
        ["Deferred", "End", "Overlap", "Serial"]
    } else {
        ["Serial", "Overlap", "End", "Deferred"]
    };
    block * 4 + order.iter().position(|name| *name == policy).unwrap()
}

pub(super) fn number(value: &Value, field: &str) -> u64 {
    value[field]
        .as_u64()
        .unwrap_or_else(|| panic!("missing or non-numeric {field}: {value}"))
}

pub(super) fn audit() {
    let dir = scratch::directory();
    let rows: Vec<_> = (0..16).map(|i| evidence::verify(&dir, i)).collect();
    let assessment = verdict::assess(&rows);
    let arms: [fairway::LedgerArm; 16] = std::array::from_fn(|i| fairway::LedgerArm {
        mode: mode(POLICIES[i]),
        busy: Some(BUSY[i]),
        basin: Some(basin::basin_arm("Pair")),
    });
    fairway::audit_ledgers(&fairway::LedgerSpec {
        label: "Outrigger",
        prefix: "outrigger",
        plan: PLAN,
        schema: "qoredb-labs/outrigger-scale/v1",
        audit_file: "outrigger-audit.json",
        scale_marker: "QOREDB_OUTRIGGER_SCALE",
        arms: &arms,
        paired: &[],
    });
    println!("Outrigger comparisons: {assessment}");
}
