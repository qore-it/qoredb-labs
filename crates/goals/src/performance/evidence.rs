//! Bind each paired observation to its executable, workload and preserved report.

use std::path::Path;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::is_sha256;
use serde::{Deserialize, Serialize};

use crate::bench_server::report::{Artifact, Publication, REPORT_SCHEMA, RunRow, check_evidence};

use super::plan::{MetricId, Mode, Scenario};
use super::{Measured, Side};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct MetricValue {
    pub metric: MetricId,
    pub value: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ModeEvidence {
    pub mode: Mode,
    pub status: String,
    pub commits: u64,
    pub logical_payload_bytes: u64,
    pub measured_seconds: f64,
    pub values: Vec<MetricValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication: Option<Publication>,
    pub errors: Vec<String>,
}

impl ModeEvidence {
    pub(crate) fn value(&self, metric: MetricId) -> Option<f64> {
        self.values
            .iter()
            .find(|value| value.metric == metric)
            .map(|value| value.value)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RunEvidence {
    pub side: Side,
    pub repetition: usize,
    /// Position in the pair: 0 ran first, 1 ran second.
    pub order: usize,
    pub group_size: usize,
    pub binary: Artifact,
    pub report_path: String,
    pub report_sha256: String,
    pub report_bytes: u64,
    pub status: String,
    pub workload_fingerprint: String,
    pub modes: Vec<ModeEvidence>,
    pub failures: Vec<String>,
}

impl RunEvidence {
    pub(crate) fn mode(&self, mode: Mode) -> Option<&ModeEvidence> {
        self.modes.iter().find(|row| row.mode == mode)
    }
}

/// Identity of one measurement inside a scenario.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunKey {
    pub side: Side,
    pub repetition: usize,
    pub order: usize,
    pub group_size: usize,
}

/// Where a captured or saved report sits. Live runs require the canonical
/// measurement directory on disk; saved replay checks a relocated path.
pub(crate) struct Placement<'a> {
    pub report_path: String,
    pub report_sha256: String,
    pub report_bytes: u64,
    pub expected_work: &'a Path,
    pub require_directory: bool,
}

pub(crate) fn extract(
    key: RunKey,
    measured: &Measured,
    expected_binary: &Artifact,
    scenario: &Scenario,
    parent: &Path,
) -> Result<RunEvidence, GoalError> {
    let context = format!(
        "{} repetition {} {}",
        scenario.name,
        key.repetition,
        key.side.label()
    );
    let expected_work = parent.canonicalize().map_err(|error| {
        GoalError::Invalid(format!(
            "{context}: the measurement directory {} is unreadable: {error}",
            parent.display()
        ))
    })?;
    let placement = Placement {
        report_path: measured.path.display().to_string(),
        report_sha256: measured.sha256.clone(),
        report_bytes: measured.bytes,
        expected_work: &expected_work,
        require_directory: true,
    };
    extract_placed(key, &measured.report, expected_binary, scenario, &placement)
}

pub(crate) fn extract_placed(
    key: RunKey,
    report: &crate::bench_server::report::Report,
    expected_binary: &Artifact,
    scenario: &Scenario,
    placement: &Placement<'_>,
) -> Result<RunEvidence, GoalError> {
    let context = format!(
        "{} repetition {} {}",
        scenario.name,
        key.repetition,
        key.side.label()
    );
    let invalid = |detail: String| GoalError::Invalid(format!("{context}: {detail}"));

    if report.schema != REPORT_SCHEMA {
        return Err(invalid(format!(
            "{} is not a bench-server report",
            placement.report_path
        )));
    }
    let workload = scenario.workload();
    if report.workload.seed != workload.seed
        || report.workload.clients != workload.clients
        || report.workload.operations != workload.operations
        || report.workload.payload_bytes != workload.payload_bytes
        || report.workload.commits != workload.total_commits() as u64
        || report.workload.logical_payload_bytes != workload.logical_bytes()
        || report.workload.fingerprint != workload.fingerprint()
    {
        return Err(invalid(
            "the report was produced by a different generated workload".into(),
        ));
    }
    if report.group_size != key.group_size {
        return Err(invalid(format!(
            "the report was measured at group size {}, not {}",
            report.group_size, key.group_size
        )));
    }
    let work = Path::new(&report.work);
    if work != placement.expected_work || (placement.require_directory && !work.is_dir()) {
        return Err(invalid(format!(
            "the report work directory {} is not the measurement directory {}",
            report.work,
            placement.expected_work.display()
        )));
    }
    if !is_sha256(&report.binary.sha256)
        || report.binary.sha256 != expected_binary.sha256
        || report.binary.bytes != expected_binary.bytes
    {
        return Err(invalid(
            "the report was produced by a different executable".into(),
        ));
    }
    if key.group_size > 1
        && report
            .runs
            .iter()
            .any(|row| row.status == "passed" && row.publication.is_none())
    {
        return Err(invalid("grouped run has no publication counters".into()));
    }
    check_evidence(report, &workload).map_err(|error| invalid(error.to_string()))?;
    let mut modes = Vec::with_capacity(2);
    let mut failures = report.failures.clone();
    for mode in [Mode::Serial, Mode::Concurrent] {
        let run = report
            .runs
            .iter()
            .find(|run| run.mode == mode.label())
            .ok_or_else(|| invalid(format!("the report has no {} run", mode.label())))?;
        let evidence = mode_evidence(run, mode)?;
        failures.extend(
            run.errors
                .iter()
                .map(|error| format!("{}: {error}", mode.label())),
        );
        modes.push(evidence);
    }
    Ok(RunEvidence {
        side: key.side,
        repetition: key.repetition,
        order: key.order,
        group_size: key.group_size,
        binary: expected_binary.clone(),
        report_path: placement.report_path.clone(),
        report_sha256: placement.report_sha256.clone(),
        report_bytes: placement.report_bytes,
        status: report.status.clone(),
        workload_fingerprint: report.workload.fingerprint.clone(),
        modes,
        failures,
    })
}

fn mode_evidence(run: &RunRow, mode: Mode) -> Result<ModeEvidence, GoalError> {
    let mut values = Vec::new();
    if run.status == "passed" {
        let missing = || GoalError::Invalid("missing verified benchmark metric".into());
        let latency = |name: &str| {
            run.latencies
                .iter()
                .find(|v| v.op == name)
                .ok_or_else(missing)
        };
        let commit = latency("commit")?;
        let point = latency("point")?;
        let store = run.store.as_ref().ok_or_else(missing)?;
        let recovery = run.recovery.as_ref().ok_or_else(missing)?;
        for metric in MetricId::ALL {
            let value = match metric {
                MetricId::CommittedTxnsPerS => run.committed_txns_per_s,
                MetricId::UsefulPayloadBytesPerS => run.payload_bytes_per_s,
                MetricId::CommitP95Us => commit.p95_us as f64,
                MetricId::CommitP99Us => commit.p99_us as f64,
                MetricId::PointP95Us => point.p95_us as f64,
                MetricId::PointP99Us => point.p99_us as f64,
                MetricId::FileBytes => store.file_bytes as f64,
                MetricId::BytesPerLogicalByte => {
                    store.file_bytes as f64 / store.logical_payload_bytes as f64
                }
                MetricId::RecoverSeconds => recovery.recover_seconds,
                MetricId::RestartSeconds => recovery.restart_seconds,
            };
            values.push(MetricValue { metric, value });
        }
    }
    Ok(ModeEvidence {
        mode,
        status: run.status.clone(),
        commits: run.commits,
        logical_payload_bytes: run.logical_payload_bytes,
        measured_seconds: run.measured_seconds,
        values,
        publication: run.publication,
        errors: run.errors.clone(),
    })
}
