//! Price interleaved 4/2 device lanes against a replayed renewal arm.
//!
//! This is a routing counterfactual. It proves no independence, approves no
//! channel or site and prices no hardware.

mod case;
mod containers;
mod prior;
pub(super) use containers::packed;
mod relay;
mod report;

#[cfg(test)]
mod tests;

use super::super::pricing::arithmetic::{mul, require};
use qoredb_goals::GoalError;
use serde_json::Value;

/// The campaign's full retained logical payload floor.
const HISTORY_FLOOR: u64 = 2_000_000_000_000_000;

/// Price every supplied independent absence bill for one lane count.
///
/// `prior` is one verified `bench-renew` four-group arm. Every billed case must
/// total one group; bills for another lane count are ignored.
pub(super) fn assess(
    prior: &Value,
    lanes: usize,
    cases: &[Value],
    allocation: u64,
    files: u64,
) -> Result<Value, GoalError> {
    let prior = prior::load(prior)?;
    let lanes = u64::try_from(lanes)
        .map_err(|_| GoalError::Invalid("lane count does not fit a byte count".into()))?;
    require(
        matches!(lanes, 1 | 4 | 8),
        "interleaved 4/2 device lanes are 1, 4 or 8 only",
    )?;
    require(
        allocation > 0 && files > 0,
        "a positive allocation and file count are required",
    )?;
    let devices = mul(4, lanes, "device count")?;
    let bills = case::price(&prior, lanes, cases)?;
    report::render(&prior, lanes, devices, allocation, files, &bills)
}
