//! Offline replay of a saved nine-pair release performance report.
//!
//! The callback supplies preserved bench-server reports at generated relative
//! paths derived from the pinned plan. No path is read from report input and
//! no process is launched.

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

use super::plan::{Mode, Plan, parse};
use super::report::Report;
use super::{NONQUALIFICATION, Side};

mod check;
mod saved;
mod validate;

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::bundle_fixture;

pub(super) const PLAN_SHA256: &str =
    "72820abc93159c2eda01e6e6bf589a21f7124beb08075ddc4fbc467c68682203";
pub(super) const PLAN_BYTES: u64 = 1457;
const PLAN: &[u8] = include_bytes!("../../../../examples/release-performance.json");
const SCENARIOS: usize = 2;
const REPETITIONS: usize = 9;
const PAIRS: usize = 18;
const VERIFIED_REPORTS: usize = 36;

pub(crate) fn summary(
    candidate_sha256: &str,
    candidate_bytes: u64,
    raw: &[u8],
    mut read: impl FnMut(&str) -> Result<Vec<u8>, GoalError>,
) -> Result<Value, GoalError> {
    let (plan, plan_sha256) = pinned_plan()?;
    let decoded = decode_performance(raw)?;
    validate::report(
        &decoded,
        &plan,
        &plan_sha256,
        candidate_sha256,
        candidate_bytes,
    )?;
    let replay = saved::recompute(&plan, &decoded, &mut read)?;
    if replay.verified != VERIFIED_REPORTS {
        return Err(GoalError::Invalid(format!(
            "expected {VERIFIED_REPORTS} preserved reports, verified {}",
            replay.verified
        )));
    }
    let outcome = super::compare::summarize(replay.scenarios);
    check::matches(&decoded, &outcome)?;
    let pairs: usize = outcome.scenarios.iter().map(|row| row.pairs.len()).sum();
    if outcome.scenarios.len() != SCENARIOS || pairs != PAIRS {
        return Err(GoalError::Invalid(format!(
            "recomputed {} scenarios and {pairs} pairs do not match the pinned plan",
            outcome.scenarios.len()
        )));
    }
    let same_executable = decoded.control.binary.sha256 == decoded.candidate.binary.sha256;
    let diagnostics = check::diagnostics(&plan, &decoded, &outcome, replay.verified);
    Ok(json!({
        "status": outcome.status,
        "passed": outcome.status == "passed",
        "same_executable": same_executable,
        "control_sha256": decoded.control.binary.sha256,
        "plan_sha256": plan_sha256,
        "candidate_sha256": candidate_sha256,
        "candidate_bytes": candidate_bytes,
        "scenarios": outcome.scenarios.len(),
        "pairs": pairs,
        "nonqualification": NONQUALIFICATION,
        "diagnostics": diagnostics,
    }))
}

pub(super) fn pinned_plan() -> Result<(Plan, String), GoalError> {
    if PLAN.len() as u64 != PLAN_BYTES {
        return Err(GoalError::Invalid(
            "the pinned release plan changed length".into(),
        ));
    }
    let digest = sha256_hex(PLAN);
    if digest != PLAN_SHA256 {
        return Err(GoalError::Invalid(
            "the pinned release plan digest changed".into(),
        ));
    }
    let plan = parse(PLAN).map_err(|error| match error {
        GoalError::Json(error) => GoalError::Invalid(format!("pinned release plan: {error}")),
        other => GoalError::Invalid(format!("pinned release plan: {other}")),
    })?;
    plan.validate()
        .map_err(|error| GoalError::Invalid(format!("pinned release plan: {error}")))?;
    if plan.repetitions != REPETITIONS
        || plan.scenarios.len() != SCENARIOS
        || plan.baseline_group_size != 8
        || plan.candidate_group_size != 8
        || plan.gated_modes != [Mode::Concurrent]
    {
        return Err(GoalError::Invalid(
            "the pinned release plan is not nine gated pairs at group 8/8".into(),
        ));
    }
    Ok((plan, digest))
}

fn decode_performance(raw: &[u8]) -> Result<Report, GoalError> {
    serde_json::from_slice(raw)
        .map_err(|error| GoalError::Invalid(format!("performance report is malformed: {error}")))
}

pub(super) fn report_relpath(scenario_index: usize, repetition: usize, side: Side) -> String {
    format!(
        "{:02}/r{:02}-{}/report.json",
        scenario_index + 1,
        repetition,
        side.label()
    )
}

pub(super) fn run_relpath(scenario_index: usize, repetition: usize, side: Side) -> String {
    format!(
        "{:02}/r{:02}-{}",
        scenario_index + 1,
        repetition,
        side.label()
    )
}
