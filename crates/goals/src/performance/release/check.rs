//! Compare recomputed evidence with the saved report using bounded float checks.

use qoredb_goals::GoalError;
use serde_json::{Value, json};

use super::super::compare::{Outcome, Verdict};
use super::super::plan::Plan;
use super::super::report::Report;
use super::NONQUALIFICATION;

const REL_TOL: f64 = 1e-12;
const ABS_TOL: f64 = 1e-9;

pub(super) fn matches(saved: &Report, outcome: &Outcome) -> Result<(), GoalError> {
    if outcome.status == "incomplete" || !matches!(outcome.status.as_str(), "passed" | "failed") {
        return Err(GoalError::Invalid(
            "recomputed evidence is incomplete; a full nine-pair report is required".into(),
        ));
    }
    if outcome.scenarios.iter().any(|row| {
        row.status == "incomplete" || !row.partial.is_empty() || !row.failed_runs.is_empty()
    }) {
        return Err(GoalError::Invalid(
            "recomputed evidence is incomplete or partial".into(),
        ));
    }
    if saved.status != outcome.status {
        return Err(GoalError::Invalid(format!(
            "performance report status {:?} differs from recomputed {:?}",
            saved.status, outcome.status
        )));
    }
    if saved.failures != outcome.failures {
        return Err(GoalError::Invalid(
            "performance report failures differ from recomputed gated failures".into(),
        ));
    }
    let expected = serde_json::to_value(&saved.scenarios)?;
    let actual = serde_json::to_value(&outcome.scenarios)?;
    compare_value(&expected, &actual, "scenarios")
}

fn compare_value(expected: &Value, actual: &Value, path: &str) -> Result<(), GoalError> {
    match (expected, actual) {
        (Value::Null, Value::Null) => Ok(()),
        (Value::Bool(left), Value::Bool(right)) if left == right => Ok(()),
        (Value::String(left), Value::String(right)) if left == right => Ok(()),
        (Value::Number(left), Value::Number(right)) => {
            if let (Some(left), Some(right)) = (left.as_i64(), right.as_i64()) {
                if left == right {
                    return Ok(());
                }
            } else if let (Some(left), Some(right)) = (left.as_u64(), right.as_u64()) {
                if left == right {
                    return Ok(());
                }
            } else if let (Some(left), Some(right)) = (left.as_f64(), right.as_f64())
                && close(left, right)
            {
                return Ok(());
            }
            Err(mismatch(path, expected, actual))
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (index, (left, right)) in left.iter().zip(right).enumerate() {
                compare_value(left, right, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        (Value::Object(left), Value::Object(right)) if left.len() == right.len() => {
            for (key, left) in left {
                let right = right
                    .get(key)
                    .ok_or_else(|| mismatch(&format!("{path}.{key}"), left, &Value::Null))?;
                compare_value(left, right, &format!("{path}.{key}"))?;
            }
            Ok(())
        }
        _ => Err(mismatch(path, expected, actual)),
    }
}

fn close(left: f64, right: f64) -> bool {
    left.is_finite()
        && right.is_finite()
        && (left - right).abs() <= ABS_TOL + REL_TOL * left.abs().max(right.abs())
}

fn mismatch(path: &str, expected: &Value, actual: &Value) -> GoalError {
    GoalError::Invalid(format!(
        "performance report differs from recomputed evidence at {path}: {expected} != {actual}"
    ))
}

pub(super) fn diagnostics(
    plan: &Plan,
    saved: &Report,
    outcome: &Outcome,
    verified: usize,
) -> Value {
    let mut ungated_regressions = Vec::new();
    let mut failed_gated_checks = Vec::new();
    let mut modes = Vec::new();
    for scenario in &outcome.scenarios {
        for mode in &scenario.modes {
            let mut checks = Vec::new();
            for check in &mode.checks {
                let row = json!({
                    "scenario": scenario.name,
                    "mode": mode.mode.label(),
                    "gated": mode.gated,
                    "metric": check.metric.label(),
                    "verdict": check.verdict.label(),
                    "baseline_median": check.baseline_median,
                    "candidate_median": check.candidate_median,
                    "change_permille": check.change_permille,
                    "tolerance_percent": check.tolerance_percent,
                    "noise_floor": check.noise_floor,
                    "floor": check.floor,
                    "cap": check.cap,
                    "detail": check.detail,
                });
                if check.verdict == Verdict::Regressed {
                    if mode.gated {
                        failed_gated_checks.push(row.clone());
                    } else {
                        ungated_regressions.push(row.clone());
                    }
                }
                checks.push(row);
            }
            modes.push(json!({
                "scenario": scenario.name,
                "mode": mode.mode.label(),
                "gated": mode.gated,
                "status": mode.status,
                "checks": checks,
            }));
        }
    }
    let same_executable = saved.control.binary.sha256 == saved.candidate.binary.sha256;
    json!({
        "nonqualification": NONQUALIFICATION,
        "replay": "offline saved-report verification; no process launched",
        "plan_name": plan.name,
        "plan_bytes": saved.plan.bytes,
        "control_bytes": saved.control.binary.bytes,
        "candidate_sha256": saved.candidate.binary.sha256,
        "candidate_bytes": saved.candidate.binary.bytes,
        "same_executable": same_executable,
        "gated_modes": plan.gated_modes.iter().map(|mode| mode.label()).collect::<Vec<_>>(),
        "repetitions": plan.repetitions,
        "verified_reports": verified,
        "ungated_regressions": ungated_regressions,
        "failed_gated_checks": failed_gated_checks,
        "failures": outcome.failures,
        "modes": modes,
    })
}
