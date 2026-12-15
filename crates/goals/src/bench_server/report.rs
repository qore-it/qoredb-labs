//! Machine-readable and human-readable serving report plus comparable
//! `--against` baselines.

use std::path::Path;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};

use super::process::Binary;
use super::protocol::VERSION;
use super::workload::Workload;

mod print;
mod publication;
pub use publication::Publication;
mod validate;

pub(crate) use print::print_human;

pub(crate) const REPORT_SCHEMA: &str = "qoredb-goals/bench-server-report/v2";
const V1: &str = "qoredb-goals/bench-server-report/v1";
fn scalar() -> usize {
    1
}
pub(crate) const TOOL: &str = "qoredb-goals bench-server";
pub(crate) const NONQUALIFICATION: &str = "local serving protocol evidence only; not multi-PB, durability, product or performance qualification";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Artifact {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WorkloadRow {
    pub seed: u64,
    pub clients: usize,
    pub operations: usize,
    pub payload_bytes: usize,
    pub commits: u64,
    pub logical_payload_bytes: u64,
    pub fingerprint: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ProtocolRow {
    pub version: u64,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    pub max_clients: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CheckRow {
    pub id: String,
    pub status: String,
    pub passed: u64,
    pub failed: u64,
    pub detail: String,
}

impl CheckRow {
    pub fn new(id: &'static str) -> Self {
        Self {
            id: id.into(),
            status: "passed".into(),
            passed: 0,
            failed: 0,
            detail: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub struct Counts {
    pub checks: u64,
    pub passed: u64,
    pub failed: u64,
    pub unchecked: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LatencyRow {
    pub op: String,
    pub count: u64,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StoreRow {
    pub store_id: String,
    pub head: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
    pub file_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RecoveryRow {
    pub acked_commits: u64,
    pub recover_seconds: f64,
    pub restart_seconds: f64,
    pub restored_head: u64,
    pub acked_prefix_present: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RunRow {
    pub mode: String,
    pub status: String,
    pub clients: usize,
    pub concurrency: usize,
    pub operations: usize,
    pub commits: u64,
    pub logical_payload_bytes: u64,
    pub measured_seconds: f64,
    pub committed_txns_per_s: f64,
    pub payload_bytes_per_s: f64,
    pub readiness_seconds: f64,
    pub latencies: Vec<LatencyRow>,
    pub store: Option<StoreRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publication: Option<Publication>,
    pub recovery: Option<RecoveryRow>,
    pub checks: Vec<CheckRow>,
    pub counts: Counts,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Comparison {
    pub same_generated_history: bool,
    pub serial_committed_txns_per_s: f64,
    pub concurrent_committed_txns_per_s: f64,
    pub serial_payload_bytes_per_s: f64,
    pub concurrent_payload_bytes_per_s: f64,
    pub txn_rate_permille: Option<i64>,
    pub payload_rate_permille: Option<i64>,
    pub commit_p95_us_permille: Option<i64>,
    pub serial_recover_seconds: Option<f64>,
    pub concurrent_recover_seconds: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ModeDelta {
    pub mode: String,
    pub committed_txns_per_s_permille: Option<i64>,
    pub payload_bytes_per_s_permille: Option<i64>,
    pub commit_p95_us_permille: Option<i64>,
    pub recover_seconds_permille: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Baseline {
    pub artifact: Artifact,
    #[serde(default = "scalar")]
    pub group_size: usize,
    pub status: String,
    pub modes: Vec<ModeDelta>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Report {
    pub schema: String,
    pub tool: String,
    pub status: String,
    pub nonqualification: String,
    pub binary: Artifact,
    pub workload: WorkloadRow,
    #[serde(default = "scalar")]
    pub group_size: usize,
    pub protocol: ProtocolRow,
    pub runs: Vec<RunRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Baseline>,
    pub counts: Counts,
    pub failures: Vec<String>,
    pub work: String,
}

impl Report {
    pub fn new(
        binary: &Binary,
        workload: WorkloadRow,
        runs: Vec<RunRow>,
        comparison: Option<Comparison>,
        baseline: Option<Baseline>,
    ) -> Self {
        let mut counts = Counts::default();
        let mut failures = Vec::new();
        for run in &runs {
            counts.checks += run.counts.checks;
            counts.passed += run.counts.passed;
            counts.failed += run.counts.failed;
            counts.unchecked += run.counts.unchecked;
            for check in &run.checks {
                if check.status == "failed" {
                    let line = format!("{} {}: {}", run.mode, check.id, check.detail);
                    if !failures.contains(&line) {
                        failures.push(line);
                    }
                }
            }
            for error in &run.errors {
                let line = format!("{}: {error}", run.mode);
                if !failures.contains(&line) {
                    failures.push(line);
                }
            }
        }
        let status = if counts.failed == 0 && counts.unchecked == 0 && !runs.is_empty() {
            "passed"
        } else {
            "failed"
        };
        Self {
            schema: REPORT_SCHEMA.into(),
            tool: TOOL.into(),
            status: status.into(),
            nonqualification: NONQUALIFICATION.into(),
            binary: binary.artifact(),
            workload,
            group_size: 1,
            protocol: ProtocolRow {
                version: VERSION,
                max_request_bytes: super::protocol::MAX_REQUEST_BYTES,
                max_response_bytes: super::protocol::MAX_RESPONSE_BYTES,
                max_clients: 64,
            },
            runs,
            comparison,
            baseline,
            counts,
            failures,
            work: String::new(),
        }
    }
}

pub fn write(path: &Path, report: &Report) -> Result<(), GoalError> {
    std::fs::write(path, encoded(report)?)?;
    Ok(())
}

pub(crate) fn encoded(report: &Report) -> Result<Vec<u8>, GoalError> {
    let mut bytes = serde_json::to_vec_pretty(report)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn check_evidence(report: &Report, workload: &Workload) -> Result<(), GoalError> {
    if report.protocol.version != VERSION {
        return Err(GoalError::Invalid(
            "wrong benchmark protocol version".into(),
        ));
    }
    validate::evidence(report, workload)
}

pub fn summarize(op: &str, samples: &[u64]) -> LatencyRow {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    LatencyRow {
        op: op.to_string(),
        count: sorted.len() as u64,
        p50_us: percentile(&sorted, 50),
        p95_us: percentile(&sorted, 95),
        p99_us: percentile(&sorted, 99),
        max_us: sorted.last().copied().unwrap_or(0),
    }
}

/// Nearest rank: the smallest sample at or above the requested quantile.
fn percentile(sorted: &[u64], percent: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    sorted[rank.min(sorted.len()) - 1]
}

pub fn compare_modes(runs: &[RunRow]) -> Option<Comparison> {
    let serial = runs.iter().find(|run| run.mode == "serial")?;
    let concurrent = runs.iter().find(|run| run.mode == "concurrent")?;
    if serial.status != "passed" || concurrent.status != "passed" {
        return None;
    }
    Some(Comparison {
        same_generated_history: commits_of(serial) == commits_of(concurrent)
            && payload_of(serial) == payload_of(concurrent)
            && serial.counts.failed == 0
            && concurrent.counts.failed == 0,
        serial_committed_txns_per_s: serial.committed_txns_per_s,
        concurrent_committed_txns_per_s: concurrent.committed_txns_per_s,
        serial_payload_bytes_per_s: serial.payload_bytes_per_s,
        concurrent_payload_bytes_per_s: concurrent.payload_bytes_per_s,
        txn_rate_permille: permille(serial.committed_txns_per_s, concurrent.committed_txns_per_s),
        payload_rate_permille: permille(serial.payload_bytes_per_s, concurrent.payload_bytes_per_s),
        commit_p95_us_permille: permille(commit_p95(serial) as f64, commit_p95(concurrent) as f64),
        serial_recover_seconds: serial.recovery.as_ref().map(|row| row.recover_seconds),
        concurrent_recover_seconds: concurrent.recovery.as_ref().map(|row| row.recover_seconds),
    })
}

/// A comparable prior report, retained only until this run's deltas exist.
pub struct BaselineSource {
    artifact: Artifact,
    group_size: usize,
    status: String,
    previous: Vec<PreviousRun>,
}

struct PreviousRun {
    mode: String,
    passed: bool,
    committed_txns_per_s: f64,
    payload_bytes_per_s: f64,
    commit_p95_us: u64,
    recover_seconds: Option<f64>,
}

impl BaselineSource {
    pub fn delta(&self, current: &[RunRow]) -> Baseline {
        let mut modes = Vec::new();
        for run in current {
            let Some(previous) = self.previous.iter().find(|row| row.mode == run.mode) else {
                continue;
            };
            if !previous.passed || run.status != "passed" {
                continue;
            }
            modes.push(ModeDelta {
                mode: run.mode.clone(),
                committed_txns_per_s_permille: permille(
                    previous.committed_txns_per_s,
                    run.committed_txns_per_s,
                ),
                payload_bytes_per_s_permille: permille(
                    previous.payload_bytes_per_s,
                    run.payload_bytes_per_s,
                ),
                commit_p95_us_permille: permille(
                    previous.commit_p95_us as f64,
                    commit_p95(run) as f64,
                ),
                recover_seconds_permille: match (
                    previous.recover_seconds,
                    run.recovery.as_ref().map(|row| row.recover_seconds),
                ) {
                    (Some(previous), Some(current)) => permille(previous, current),
                    _ => None,
                },
            });
        }
        Baseline {
            artifact: self.artifact.clone(),
            group_size: self.group_size,
            status: self.status.clone(),
            modes,
        }
    }
}

pub fn baseline(
    bytes: &[u8],
    workload: &Workload,
    path: &str,
) -> Result<BaselineSource, GoalError> {
    let report: Report = serde_json::from_slice(bytes).map_err(|error| {
        GoalError::Invalid(format!(
            "{path}: --against is not a bench-server report: {error}"
        ))
    })?;
    if !matches!(report.schema.as_str(), REPORT_SCHEMA | V1) {
        return Err(GoalError::Invalid(format!(
            "{path}: --against schema {:?} is not {REPORT_SCHEMA}",
            report.schema
        )));
    }
    if report.protocol.version != VERSION {
        return Err(GoalError::Invalid(format!(
            "{path}: --against protocol version {} differs from {VERSION}",
            report.protocol.version
        )));
    }
    if report.workload.fingerprint != workload.fingerprint()
        || report.workload.clients != workload.clients
        || report.workload.operations != workload.operations
        || report.workload.payload_bytes != workload.payload_bytes
        || report.workload.seed != workload.seed
    {
        return Err(GoalError::Invalid(format!(
            "{path}: --against was produced by a different generated workload"
        )));
    }
    validate::evidence(&report, workload)?;
    Ok(BaselineSource {
        group_size: report.group_size,
        artifact: Artifact {
            path: path.to_string(),
            sha256: sha256_hex(bytes),
            bytes: bytes.len() as u64,
        },
        status: report.status,
        previous: report
            .runs
            .iter()
            .map(|run| PreviousRun {
                mode: run.mode.clone(),
                passed: run.status == "passed",
                committed_txns_per_s: run.committed_txns_per_s,
                payload_bytes_per_s: run.payload_bytes_per_s,
                commit_p95_us: commit_p95(run),
                recover_seconds: run.recovery.as_ref().map(|row| row.recover_seconds),
            })
            .collect(),
    })
}

fn permille(previous: f64, current: f64) -> Option<i64> {
    if previous > 0.0 {
        Some(((current - previous) / previous * 1000.0).round() as i64)
    } else {
        None
    }
}

fn commits_of(run: &RunRow) -> u64 {
    run.commits
}

fn payload_of(run: &RunRow) -> u64 {
    run.logical_payload_bytes
}

fn commit_p95(run: &RunRow) -> u64 {
    run.latencies
        .iter()
        .find(|row| row.op == "commit")
        .map(|row| row.p95_us)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
