//! Read and verify preserved bench-server reports through generated paths.

use std::path::Path;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::{is_sha256, sha256_hex};

use crate::bench_server::report::{Artifact, Report as BenchReport};

use super::super::Side;
use super::super::compare::{self, PairRow, ScenarioRow};
use super::super::evidence::{self, Placement, RunEvidence, RunKey};
use super::super::plan::{Plan, Scenario};
use super::super::report::Report;
use super::{report_relpath, run_relpath};

pub(super) struct Replay {
    pub scenarios: Vec<ScenarioRow>,
    pub verified: usize,
}

struct Source<'a> {
    plan: &'a Plan,
    saved: &'a Report,
    root: &'a Path,
}

struct Slot<'a> {
    scenario: &'a Scenario,
    saved_scenario: &'a ScenarioRow,
    index: usize,
    repetition: usize,
    side: Side,
    order: usize,
}

pub(super) fn recompute(
    plan: &Plan,
    saved: &Report,
    read: &mut impl FnMut(&str) -> Result<Vec<u8>, GoalError>,
) -> Result<Replay, GoalError> {
    let source = Source {
        plan,
        saved,
        root: Path::new(&saved.work),
    };
    let mut scenarios = Vec::with_capacity(plan.scenarios.len());
    let mut verified = 0;
    for (index, scenario) in plan.scenarios.iter().enumerate() {
        let saved_scenario = &saved.scenarios[index];
        let mut pairs = Vec::with_capacity(plan.repetitions);
        for repetition in 1..=plan.repetitions {
            let baseline_order = if repetition % 2 == 1 { 0 } else { 1 };
            let baseline = load(
                &source,
                &Slot {
                    scenario,
                    saved_scenario,
                    index,
                    repetition,
                    side: Side::Baseline,
                    order: baseline_order,
                },
                read,
                &mut verified,
            )?;
            let candidate = load(
                &source,
                &Slot {
                    scenario,
                    saved_scenario,
                    index,
                    repetition,
                    side: Side::Candidate,
                    order: 1 - baseline_order,
                },
                read,
                &mut verified,
            )?;
            pairs.push(PairRow {
                repetition,
                baseline,
                candidate,
            });
        }
        scenarios.push(compare::assemble_scenario(
            plan,
            scenario,
            pairs,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ));
    }
    Ok(Replay {
        scenarios,
        verified,
    })
}

fn load(
    source: &Source<'_>,
    slot: &Slot<'_>,
    read: &mut impl FnMut(&str) -> Result<Vec<u8>, GoalError>,
    verified: &mut usize,
) -> Result<RunEvidence, GoalError> {
    let rel = report_relpath(slot.index, slot.repetition, slot.side);
    let expected_work = source
        .root
        .join(run_relpath(slot.index, slot.repetition, slot.side));
    let expected_path = source.root.join(&rel).display().to_string();
    let bytes = read(&rel).map_err(|error| GoalError::Invalid(format!("{rel}: {error}")))?;
    *verified += 1;
    let saved_pair = &slot.saved_scenario.pairs[slot.repetition - 1];
    let embedded = match slot.side {
        Side::Baseline => &saved_pair.baseline,
        Side::Candidate => &saved_pair.candidate,
    };
    let digest = sha256_hex(&bytes);
    if bytes.len() as u64 != embedded.report_bytes || digest != embedded.report_sha256 {
        return Err(GoalError::Invalid(format!(
            "{rel}: preserved benchmark digest or size differs from the report"
        )));
    }
    if !is_sha256(&embedded.report_sha256) {
        return Err(GoalError::Invalid(format!(
            "{rel}: report digest is not a SHA-256 value"
        )));
    }
    let bench: BenchReport = serde_json::from_slice(&bytes).map_err(|error| {
        GoalError::Invalid(format!("{rel}: preserved benchmark is malformed: {error}"))
    })?;
    let (expected_binary, group_size): (&Artifact, usize) = match slot.side {
        Side::Baseline => (
            &source.saved.control.binary,
            source.plan.baseline_group_size,
        ),
        Side::Candidate => (
            &source.saved.candidate.binary,
            source.plan.candidate_group_size,
        ),
    };
    let placement = Placement {
        report_path: expected_path,
        report_sha256: digest,
        report_bytes: bytes.len() as u64,
        expected_work: &expected_work,
        require_directory: false,
    };
    let run = evidence::extract_placed(
        RunKey {
            side: slot.side,
            repetition: slot.repetition,
            order: slot.order,
            group_size,
        },
        &bench,
        expected_binary,
        slot.scenario,
        &placement,
    )?;
    if run.status != "passed"
        || !run.failures.is_empty()
        || run.modes.iter().any(|mode| mode.status != "passed")
    {
        return Err(GoalError::Invalid(format!(
            "{rel}: saved benchmark is not a complete passing run"
        )));
    }
    Ok(run)
}
