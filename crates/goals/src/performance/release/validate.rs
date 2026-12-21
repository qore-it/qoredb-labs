//! Validate report metadata, pins, shapes and pair identities before replay.

use std::path::Path;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::is_sha256;

use super::super::Side;
use super::super::plan::{Mode, Plan};
use super::super::report::{REPORT_SCHEMA, Report};
use super::{PLAN_BYTES, report_relpath};

pub(super) fn report(
    report: &Report,
    plan: &Plan,
    plan_sha256: &str,
    candidate_sha256: &str,
    candidate_bytes: u64,
) -> Result<(), GoalError> {
    let invalid = |detail: String| GoalError::Invalid(format!("performance report: {detail}"));
    if report.schema != REPORT_SCHEMA
        || report.tool != super::super::report::TOOL
        || report.nonqualification != super::super::NONQUALIFICATION
    {
        return Err(invalid("unexpected schema, tool or qualification".into()));
    }
    if report.repetitions != plan.repetitions {
        return Err(invalid(format!(
            "repetitions {} differs from the pinned {}",
            report.repetitions, plan.repetitions
        )));
    }
    if report.plan.sha256 != plan_sha256
        || report.plan.bytes != PLAN_BYTES
        || report.plan.path.is_empty()
    {
        return Err(invalid(
            "plan artifact does not match the pinned plan".into(),
        ));
    }
    if report.work.is_empty() {
        return Err(invalid("the measurement root is empty".into()));
    }
    if !matches!(report.status.as_str(), "passed" | "failed") {
        return Err(invalid(
            "only a complete passed or failed report can be replayed".into(),
        ));
    }
    if !is_sha256(candidate_sha256)
        || candidate_bytes == 0
        || report.candidate.binary.sha256 != candidate_sha256
        || report.candidate.binary.bytes != candidate_bytes
    {
        return Err(invalid(
            "candidate subject does not match the reported executable".into(),
        ));
    }
    if !is_sha256(&report.control.binary.sha256) || report.control.binary.bytes == 0 {
        return Err(invalid("control executable identity is invalid".into()));
    }
    if report.control.side != Side::Baseline || report.candidate.side != Side::Candidate {
        return Err(invalid("control and candidate sides are reversed".into()));
    }
    if report.control.group_size != plan.baseline_group_size
        || report.candidate.group_size != plan.candidate_group_size
    {
        return Err(invalid("group sizes differ from the pinned plan".into()));
    }
    let same = report.control.binary.sha256 == report.candidate.binary.sha256;
    if report.same_executable != same {
        return Err(invalid(
            "same_executable disagrees with the binary digests".into(),
        ));
    }
    if report.modes.len() != 2 {
        return Err(invalid("both measurement modes must be reported".into()));
    }
    for (row, mode) in report.modes.iter().zip([Mode::Serial, Mode::Concurrent]) {
        if row.mode != mode || !row.measured || row.gated != plan.gated_modes.contains(&mode) {
            return Err(invalid(format!(
                "mode {} gate metadata is invalid",
                mode.label()
            )));
        }
    }
    if report.scenarios.len() != plan.scenarios.len() {
        return Err(invalid(
            "scenario count differs from the pinned plan".into(),
        ));
    }
    let root = Path::new(&report.work);
    for (index, (scenario, row)) in plan.scenarios.iter().zip(&report.scenarios).enumerate() {
        let workload = scenario.workload();
        if row.name != scenario.name {
            return Err(invalid(format!(
                "scenario name {:?} is not pinned {:?}",
                row.name, scenario.name
            )));
        }
        let shape = &row.shape;
        if shape.clients != scenario.clients
            || shape.operations != scenario.operations
            || shape.payload_bytes != scenario.payload_bytes
            || shape.commits != workload.total_commits() as u64
            || shape.logical_payload_bytes != workload.logical_bytes()
            || row.workload_fingerprint != workload.fingerprint()
        {
            return Err(invalid(format!(
                "scenario {:?} shape or workload differs",
                scenario.name
            )));
        }
        if row.pairs.len() != plan.repetitions {
            return Err(invalid(format!(
                "scenario {:?} has {} pairs, not {}",
                scenario.name,
                row.pairs.len(),
                plan.repetitions
            )));
        }
        if !row.partial.is_empty() || !row.failed_runs.is_empty() || !row.problems.is_empty() {
            return Err(invalid(format!(
                "scenario {:?} is incomplete or partial",
                scenario.name
            )));
        }
        if !matches!(row.status.as_str(), "passed" | "failed")
            || row.modes.len() != 2
            || row.modes.iter().any(|mode| mode.status == "incomplete")
        {
            return Err(invalid(format!(
                "scenario {:?} is incomplete",
                scenario.name
            )));
        }
        for (pair_index, pair) in row.pairs.iter().enumerate() {
            let repetition = pair_index + 1;
            if pair.repetition != repetition {
                return Err(invalid(format!(
                    "scenario {:?} pairs are reordered or misnumbered",
                    scenario.name
                )));
            }
            let baseline_order = if repetition % 2 == 1 { 0 } else { 1 };
            check_run(
                &pair.baseline,
                &ExpectedRun {
                    side: Side::Baseline,
                    repetition,
                    order: baseline_order,
                    group_size: plan.baseline_group_size,
                    binary: &report.control.binary,
                    path: &root.join(report_relpath(index, repetition, Side::Baseline)),
                },
                &invalid,
            )?;
            check_run(
                &pair.candidate,
                &ExpectedRun {
                    side: Side::Candidate,
                    repetition,
                    order: 1 - baseline_order,
                    group_size: plan.candidate_group_size,
                    binary: &report.candidate.binary,
                    path: &root.join(report_relpath(index, repetition, Side::Candidate)),
                },
                &invalid,
            )?;
        }
    }
    Ok(())
}

struct ExpectedRun<'a> {
    side: Side,
    repetition: usize,
    order: usize,
    group_size: usize,
    binary: &'a crate::bench_server::report::Artifact,
    path: &'a Path,
}

fn check_run(
    run: &super::super::evidence::RunEvidence,
    expected: &ExpectedRun<'_>,
    invalid: &impl Fn(String) -> GoalError,
) -> Result<(), GoalError> {
    if run.side != expected.side
        || run.repetition != expected.repetition
        || run.order != expected.order
        || run.group_size != expected.group_size
    {
        return Err(invalid(format!(
            "repetition {} {} identity or order is invalid",
            expected.repetition,
            expected.side.label()
        )));
    }
    if run.binary.path != expected.binary.path
        || run.binary.sha256 != expected.binary.sha256
        || run.binary.bytes != expected.binary.bytes
    {
        return Err(invalid(format!(
            "repetition {} {} binary metadata differs from its side",
            expected.repetition,
            expected.side.label()
        )));
    }
    if run.report_path != expected.path.display().to_string()
        || !is_sha256(&run.report_sha256)
        || run.report_bytes == 0
    {
        return Err(invalid(format!(
            "repetition {} {} preserved path or digest is invalid",
            expected.repetition,
            expected.side.label()
        )));
    }
    if run.status != "passed"
        || !run.failures.is_empty()
        || run.modes.len() != 2
        || run.modes[0].mode != Mode::Serial
        || run.modes[1].mode != Mode::Concurrent
        || run.modes.iter().any(|mode| mode.status != "passed")
    {
        return Err(invalid(format!(
            "repetition {} {} is not a complete passing run",
            expected.repetition,
            expected.side.label()
        )));
    }
    Ok(())
}
