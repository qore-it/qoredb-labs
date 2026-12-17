//! Pair the repeated runs, take per-metric medians and classify
//! direction-correct changes against the plan's explicit tolerances.

use std::path::Path;

use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

use super::evidence::{self, ModeEvidence, RunEvidence};
use super::plan::{Direction, MetricId, MetricPlan, Mode, Plan, Scenario};
use super::{MAX_PARENT_BYTES, Side, Target};

mod pairing;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Shape {
    pub clients: usize,
    pub operations: usize,
    pub payload_bytes: usize,
    pub commits: u64,
    pub logical_payload_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PairRow {
    pub repetition: usize,
    pub baseline: RunEvidence,
    pub candidate: RunEvidence,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct FailedRunRow {
    pub side: Side,
    pub repetition: usize,
    pub order: usize,
    pub parent: String,
    pub error: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    Regressed,
    Improved,
    Unchanged,
    #[serde(rename = "missing-evidence")]
    Missing,
}

impl Verdict {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Regressed => "regressed",
            Self::Improved => "improved",
            Self::Unchanged => "unchanged",
            Self::Missing => "missing-evidence",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct MetricCheck {
    pub metric: MetricId,
    pub direction: Direction,
    pub unit: String,
    pub tolerance_percent: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise_floor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_median: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_permille: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<pairing::Diagnostics>,
    pub verdict: Verdict,
    pub detail: String,
}

impl MetricCheck {
    pub(crate) fn direction_label(&self) -> &'static str {
        match self.direction {
            Direction::Higher => "higher is better",
            Direction::Lower => "lower is better",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ModeRow {
    pub mode: Mode,
    pub gated: bool,
    pub status: String,
    pub checks: Vec<MetricCheck>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ScenarioRow {
    pub name: String,
    pub shape: Shape,
    pub workload_fingerprint: String,
    pub status: String,
    pub pairs: Vec<PairRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partial: Vec<RunEvidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_runs: Vec<FailedRunRow>,
    pub modes: Vec<ModeRow>,
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Outcome {
    pub status: String,
    pub scenarios: Vec<ScenarioRow>,
    pub failures: Vec<String>,
}

pub(crate) fn compare(
    plan: &Plan,
    control: &dyn Target,
    candidate: &dyn Target,
    work: &Path,
) -> Result<Outcome, GoalError> {
    let mut scenarios = Vec::with_capacity(plan.scenarios.len());
    for (index, scenario) in plan.scenarios.iter().enumerate() {
        scenarios.push(run_scenario(
            plan, scenario, index, control, candidate, work,
        )?);
    }
    let mut failures = Vec::new();
    for scenario in &scenarios {
        failures.extend(scenario.problems.iter().cloned());
        for mode in &scenario.modes {
            for check in &mode.checks {
                if check.verdict == Verdict::Missing {
                    failures.push(format!(
                        "{} {} {}: missing evidence",
                        scenario.name,
                        mode.mode.label(),
                        check.metric.label()
                    ));
                } else if check.verdict == Verdict::Regressed && mode.gated {
                    failures.push(regression_line(scenario, mode, check));
                }
            }
        }
    }
    let status = if scenarios.iter().any(|row| row.status == "incomplete") {
        "incomplete"
    } else if scenarios.iter().any(|row| row.status == "failed") {
        "failed"
    } else {
        "passed"
    };
    Ok(Outcome {
        status: status.into(),
        scenarios,
        failures,
    })
}

fn regression_line(scenario: &ScenarioRow, mode: &ModeRow, check: &MetricCheck) -> String {
    format!(
        "{} {} {}: {} -> {} {} ({} permille, tolerance {}%, {})",
        scenario.name,
        mode.mode.label(),
        check.metric.label(),
        median_text(check.baseline_median),
        median_text(check.candidate_median),
        check.unit,
        check
            .change_permille
            .map_or_else(|| "n/a".to_string(), |change| change.to_string()),
        check.tolerance_percent,
        if check.detail.is_empty() {
            "beyond tolerance"
        } else {
            check.detail.as_str()
        }
    )
}

fn median_text(value: Option<f64>) -> String {
    value.map_or_else(|| "missing".into(), |value| format!("{value:.3}"))
}

fn run_scenario(
    plan: &Plan,
    scenario: &Scenario,
    index: usize,
    control_target: &dyn Target,
    candidate_target: &dyn Target,
    work: &Path,
) -> Result<ScenarioRow, GoalError> {
    let workload = scenario.workload();
    let dir = work.join(format!("{:02}", index + 1));
    std::fs::create_dir(&dir).map_err(|error| {
        GoalError::Invalid(format!(
            "cannot create {} under --work: {error}",
            dir.display()
        ))
    })?;
    let mut pairs = Vec::with_capacity(plan.repetitions);
    let mut partial = Vec::new();
    let mut failed_runs = Vec::new();
    let mut problems = Vec::new();
    for repetition in 1..=plan.repetitions {
        let sides = if repetition % 2 == 1 {
            [Side::Baseline, Side::Candidate]
        } else {
            [Side::Candidate, Side::Baseline]
        };
        let mut runs: Vec<RunEvidence> = Vec::with_capacity(2);
        let mut stop = false;
        for (order, side) in sides.iter().enumerate() {
            let parent = dir.join(format!("r{repetition:02}-{}", side.label()));
            let bytes = std::os::unix::ffi::OsStrExt::as_bytes(parent.as_os_str()).len();
            if bytes > MAX_PARENT_BYTES {
                return Err(GoalError::Invalid(format!(
                    "the measurement directory is {bytes} bytes; the runner's socket path must stay within 107 bytes, so keep --work shorter"
                )));
            }
            let (target, group_size) = if *side == Side::Baseline {
                (control_target, plan.baseline_group_size)
            } else {
                (candidate_target, plan.candidate_group_size)
            };
            let expected = target.artifact();
            match target.measure(&parent, &workload, group_size) {
                Ok(measured) => {
                    let run = evidence::extract(
                        evidence::RunKey {
                            side: *side,
                            repetition,
                            order,
                            group_size,
                        },
                        &measured,
                        &expected,
                        scenario,
                        &parent,
                    )?;
                    if run.status != "passed" {
                        problems.push(format!(
                            "{} repetition {repetition} {} run {}",
                            scenario.name,
                            side.label(),
                            run.status
                        ));
                        stop = true;
                    }
                    runs.push(run);
                }
                Err(error) => {
                    problems.push(format!(
                        "{} repetition {repetition} {}: {error}",
                        scenario.name,
                        side.label()
                    ));
                    failed_runs.push(FailedRunRow {
                        side: *side,
                        repetition,
                        order,
                        parent: parent.display().to_string(),
                        error: error.to_string(),
                    });
                    stop = true;
                    break;
                }
            }
        }
        if runs.len() == 2 {
            let (baseline, candidate_run) = match (runs[0].side, runs[1].side) {
                (Side::Baseline, Side::Candidate) => (runs[0].clone(), runs[1].clone()),
                (Side::Candidate, Side::Baseline) => (runs[1].clone(), runs[0].clone()),
                _ => {
                    return Err(GoalError::Invalid(format!(
                        "{} repetition {repetition}: a pair measured the same side twice",
                        scenario.name
                    )));
                }
            };
            pairs.push(PairRow {
                repetition,
                baseline,
                candidate: candidate_run,
            });
        } else {
            partial.extend(runs);
        }
        if stop {
            break;
        }
    }
    let modes = mode_rows(plan, &pairs);
    let incomplete = pairs.len() != plan.repetitions
        || !problems.is_empty()
        || modes.iter().any(|row| row.status == "incomplete");
    let status = if incomplete {
        "incomplete"
    } else if modes
        .iter()
        .any(|row| row.gated && row.status == "regressed")
    {
        "failed"
    } else {
        "passed"
    };
    Ok(ScenarioRow {
        name: scenario.name.clone(),
        shape: Shape {
            clients: scenario.clients,
            operations: scenario.operations,
            payload_bytes: scenario.payload_bytes,
            commits: workload.total_commits() as u64,
            logical_payload_bytes: workload.logical_bytes(),
        },
        workload_fingerprint: workload.fingerprint(),
        status: status.into(),
        pairs,
        partial,
        failed_runs,
        modes,
        problems,
    })
}

fn mode_rows(plan: &Plan, pairs: &[PairRow]) -> Vec<ModeRow> {
    let mut rows = Vec::with_capacity(2);
    let complete = if pairs.len() == plan.repetitions {
        pairs
    } else {
        &[]
    };
    for mode in [Mode::Serial, Mode::Concurrent] {
        let gated = plan.gated_modes.contains(&mode);
        let checks: Vec<MetricCheck> = plan
            .metrics
            .iter()
            .map(|metric| metric_check(mode, metric, complete))
            .collect();
        let missing = pairs.len() != plan.repetitions
            || checks.iter().any(|check| check.verdict == Verdict::Missing);
        let status = if missing {
            "incomplete"
        } else if checks
            .iter()
            .any(|check| check.verdict == Verdict::Regressed)
        {
            "regressed"
        } else if checks
            .iter()
            .any(|check| check.verdict == Verdict::Improved)
        {
            "improved"
        } else {
            "unchanged"
        };
        rows.push(ModeRow {
            mode,
            gated,
            status: status.into(),
            checks,
        });
    }
    rows
}

fn metric_check(mode: Mode, metric: &MetricPlan, pairs: &[PairRow]) -> MetricCheck {
    let baseline = median(mode, metric.id, Side::Baseline, pairs);
    let candidate = median(mode, metric.id, Side::Candidate, pairs);
    let change_permille = match (baseline, candidate) {
        (Some(b), Some(c)) if b > 0.0 && c.is_finite() => {
            Some(((c / b - 1.0) * 1000.0).round() as i64)
        }
        _ => None,
    };
    let (verdict, detail) = match (baseline, candidate) {
        (Some(b), Some(c)) if b.is_finite() && c.is_finite() => classify(metric, b, c),
        _ => (
            Verdict::Missing,
            "not every repetition produced this metric".into(),
        ),
    };
    MetricCheck {
        metric: metric.id,
        direction: metric.id.direction(),
        unit: metric.id.unit().into(),
        tolerance_percent: metric.tolerance_percent,
        noise_floor: metric.noise_floor,
        floor: metric.floor,
        cap: metric.cap,
        baseline_median: baseline,
        candidate_median: candidate,
        change_permille,
        pairing: pairing::analyze(mode, metric, pairs),
        verdict,
        detail,
    }
}

fn median(mode: Mode, metric: MetricId, side: Side, pairs: &[PairRow]) -> Option<f64> {
    let mut values = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let run = match side {
            Side::Baseline => &pair.baseline,
            Side::Candidate => &pair.candidate,
        };
        let row: &ModeEvidence = run.mode(mode)?;
        values.push(row.value(metric)?);
    }
    median_odd(values)
}

/// The plan keeps the repetition count odd, so the median is a real run.
pub(crate) fn median_odd(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() || values.len().is_multiple_of(2) {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

fn classify(metric: &MetricPlan, baseline: f64, candidate: f64) -> (Verdict, String) {
    let tolerance = metric.tolerance_percent / 100.0;
    let lower = baseline * (1.0 - tolerance);
    let upper = baseline * (1.0 + tolerance);
    let delta = (candidate - baseline).abs();
    let noise = metric.noise_floor.unwrap_or(0.0);
    let within_noise = delta <= noise;
    let mut verdict = if within_noise {
        Verdict::Unchanged
    } else {
        match metric.id.direction() {
            Direction::Higher if candidate < lower => Verdict::Regressed,
            Direction::Higher if candidate > upper => Verdict::Improved,
            Direction::Lower if candidate > upper => Verdict::Regressed,
            Direction::Lower if candidate < lower => Verdict::Improved,
            _ => Verdict::Unchanged,
        }
    };
    let mut detail = match verdict {
        Verdict::Regressed => format!(
            "{} beyond the {}% tolerance",
            if metric.id.direction() == Direction::Higher {
                "fall"
            } else {
                "rise"
            },
            metric.tolerance_percent
        ),
        Verdict::Improved => format!("better beyond the {}% tolerance", metric.tolerance_percent),
        Verdict::Unchanged if within_noise && delta > 0.0 => {
            format!("within the absolute noise band {noise}")
        }
        _ => String::new(),
    };
    if let Some(floor) = metric.floor
        && candidate < floor
    {
        verdict = Verdict::Regressed;
        detail = format!("below the absolute floor {floor}");
    }
    if let Some(cap) = metric.cap
        && candidate > cap
    {
        verdict = Verdict::Regressed;
        detail = format!("above the absolute cap {cap}");
    }
    (verdict, detail)
}
