//! Machine-readable performance check report and its human summary.

use std::path::Path;

use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

use crate::bench_server::report::Artifact;

use super::compare::{MetricCheck, Outcome, ScenarioRow, Verdict};
use super::plan::{Artifact as PlanArtifact, Mode, Plan};
use super::{NONQUALIFICATION, Side};

pub(crate) const REPORT_SCHEMA: &str = "qoredb-goals/performance-report/v1";
pub(crate) const TOOL: &str = "qoredb-goals check-performance";

impl Outcome {
    pub(super) fn verify_files(&self) -> Result<(), GoalError> {
        for scenario in &self.scenarios {
            let paired = scenario
                .pairs
                .iter()
                .flat_map(|p| [&p.baseline, &p.candidate]);
            for run in paired.chain(&scenario.partial) {
                let raw = crate::records::read_bytes(&run.report_path)?;
                if raw.len() as u64 != run.report_bytes
                    || qoredb_goals::canonical::sha256_hex(&raw) != run.report_sha256
                {
                    return Err(GoalError::Invalid(format!(
                        "preserved benchmark changed: {}",
                        run.report_path
                    )));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BinaryRow {
    pub side: Side,
    pub binary: Artifact,
    pub group_size: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ModeGateRow {
    pub mode: Mode,
    pub measured: bool,
    pub gated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Report {
    pub schema: String,
    pub tool: String,
    pub status: String,
    pub nonqualification: String,
    pub plan: PlanArtifact,
    pub repetitions: usize,
    pub control: BinaryRow,
    pub candidate: BinaryRow,
    pub same_executable: bool,
    pub modes: Vec<ModeGateRow>,
    pub scenarios: Vec<ScenarioRow>,
    pub failures: Vec<String>,
    pub work: String,
}

impl Report {
    pub(crate) fn new(
        plan: &Plan,
        artifact: PlanArtifact,
        control: Artifact,
        candidate: Artifact,
        outcome: Outcome,
        work: &Path,
    ) -> Self {
        Self {
            schema: REPORT_SCHEMA.into(),
            tool: TOOL.into(),
            status: outcome.status,
            nonqualification: NONQUALIFICATION.into(),
            plan: artifact,
            repetitions: plan.repetitions,
            same_executable: control.sha256 == candidate.sha256,
            control: BinaryRow {
                side: Side::Baseline,
                binary: control,
                group_size: plan.baseline_group_size,
            },
            candidate: BinaryRow {
                side: Side::Candidate,
                binary: candidate,
                group_size: plan.candidate_group_size,
            },
            modes: [Mode::Serial, Mode::Concurrent]
                .into_iter()
                .map(|mode| ModeGateRow {
                    mode,
                    measured: true,
                    gated: plan.gated_modes.contains(&mode),
                })
                .collect(),
            scenarios: outcome.scenarios,
            failures: outcome.failures,
            work: work.display().to_string(),
        }
    }
}

pub(crate) fn encoded(report: &Report) -> Result<Vec<u8>, GoalError> {
    let mut text = serde_json::to_string_pretty(report)?;
    text.push('\n');
    Ok(text.into_bytes())
}

pub(crate) fn write(path: &Path, report: &Report) -> Result<(), GoalError> {
    std::fs::write(path, encoded(report)?)?;
    Ok(())
}

pub(crate) fn print_human(report: &Report, path: &Path) {
    let gated = report
        .modes
        .iter()
        .filter(|row| row.gated)
        .map(|row| row.mode.label())
        .collect::<Vec<_>>()
        .join(", ");
    println!(
        "check-performance {}: {} scenario(s) x {} repetitions; gated modes {}",
        report.status.to_uppercase(),
        report.scenarios.len(),
        report.repetitions,
        gated
    );
    println!(
        "  control   {} ({} bytes, sha256 {}) group {}",
        report.control.binary.path,
        report.control.binary.bytes,
        report.control.binary.sha256,
        report.control.group_size
    );
    println!(
        "  candidate {} ({} bytes, sha256 {}) group {}{}",
        report.candidate.binary.path,
        report.candidate.binary.bytes,
        report.candidate.binary.sha256,
        report.candidate.group_size,
        if report.same_executable && report.control.group_size == report.candidate.group_size {
            " [same executable and settings; noise control]"
        } else if report.same_executable {
            " [same executable; different publication widths]"
        } else {
            ""
        }
    );
    for scenario in &report.scenarios {
        println!(
            "  {} [{}] {} commits, {} logical bytes; workload {}",
            scenario.name,
            scenario.status,
            scenario.shape.commits,
            scenario.shape.logical_payload_bytes,
            scenario.workload_fingerprint
        );
        for mode in &scenario.modes {
            println!(
                "    {} ({}) {}",
                mode.mode.label(),
                if mode.gated { "gated" } else { "measured" },
                mode.status
            );
            for check in &mode.checks {
                if !mode.gated && check.verdict == Verdict::Unchanged {
                    continue;
                }
                println!("      {}", check_line(check));
                if check.verdict == Verdict::Regressed
                    && let Some(d) = &check.pairing
                {
                    println!(
                        "        paired delta [{:+.3}, {:+.3}, {:+.3}] {}; regressions with control first: {}, candidate first: {}",
                        d.min_delta,
                        d.median_delta,
                        d.max_delta,
                        check.unit,
                        d.baseline_first.regressed,
                        d.candidate_first.regressed
                    );
                }
            }
        }
        for problem in &scenario.problems {
            println!("    problem {problem}");
        }
    }
    println!("  report {}", path.display());
    println!("  {NONQUALIFICATION}");
    for failure in report.failures.iter().take(20) {
        println!("  {failure}");
    }
}

fn check_line(check: &MetricCheck) -> String {
    let baseline = check
        .baseline_median
        .map_or_else(|| "missing".to_string(), |value| format!("{value:.3}"));
    let candidate = check
        .candidate_median
        .map_or_else(|| "missing".to_string(), |value| format!("{value:.3}"));
    let change = check
        .change_permille
        .map_or_else(|| "n/a".to_string(), |change| format!("{change:+}‰"));
    let bound = match (check.floor, check.cap) {
        (Some(floor), _) => format!(" floor {floor}"),
        (_, Some(cap)) => format!(" cap {cap}"),
        _ => String::new(),
    };
    let noise = check
        .noise_floor
        .map_or_else(String::new, |noise| format!(" noise {noise}"));
    format!(
        "{} [{}] {baseline} -> {candidate} {} ({change}, tolerance {}%{noise}{bound}): {} {}",
        check.metric.label(),
        check.direction_label(),
        check.unit,
        check.tolerance_percent,
        check.verdict.label(),
        check.detail
    )
}
