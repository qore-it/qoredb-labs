//! Synthetic timing evidence: real report files, no subprocess.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use qoredb_goals::GoalError;

use crate::bench_server::CHECK_IDS;
use crate::bench_server::report::{
    Artifact, CheckRow, Counts, LatencyRow, NONQUALIFICATION, ProtocolRow, Publication,
    REPORT_SCHEMA, RecoveryRow, Report, RunRow, StoreRow, TOOL,
};
use crate::bench_server::workload::Workload;

use super::super::plan::{MetricId, Mode};
use super::super::{Measured, Side, Target};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub txns_per_s: f64,
    pub commit_p95: u64,
    pub commit_p99: u64,
    pub point_p95: u64,
    pub point_p99: u64,
    pub file_bytes: u64,
    pub recover: f64,
    pub restart: f64,
}

impl Sample {
    /// A stable passing measurement around 200 txn/s.
    pub(crate) const fn steady() -> Self {
        Self {
            txns_per_s: 200.0,
            commit_p95: 400,
            commit_p99: 900,
            point_p95: 120,
            point_p99: 300,
            file_bytes: 700_000,
            recover: 0.40,
            restart: 0.60,
        }
    }

    pub(crate) fn with_rate(txns_per_s: f64) -> Self {
        Self {
            txns_per_s,
            ..Self::steady()
        }
    }
}

pub(crate) fn artifact(sha: &str, path: &str) -> Artifact {
    Artifact {
        path: path.into(),
        sha256: sha.into(),
        bytes: 4096,
    }
}

pub(crate) fn sha(byte: char) -> String {
    byte.to_string().repeat(64)
}

pub(crate) fn latency(op: &str, count: u64, p95: u64, p99: u64) -> LatencyRow {
    LatencyRow {
        op: op.into(),
        count,
        p50_us: p95,
        p95_us: p95,
        p99_us: p99,
        max_us: p99,
    }
}

fn publication(group_size: usize, commits: u64) -> Option<Publication> {
    (group_size > 1).then_some(Publication {
        group_size,
        requests: commits,
        positions: commits,
        durable_commits: commits,
        shared_commits: 0,
        shared_positions: 0,
        replays: 0,
        rejected: 0,
        failed: 0,
        largest_group: 1,
        isolated_batches: 0,
    })
}

fn checks(pass: bool) -> (Vec<CheckRow>, Counts) {
    let mut counts = Counts {
        checks: CHECK_IDS.len() as u64,
        ..Counts::default()
    };
    let checks = CHECK_IDS
        .iter()
        .map(|id| {
            let mut row = CheckRow::new(id);
            if pass {
                row.passed = 1;
                counts.passed += 1;
            } else if *id == "writes.acks" {
                row.status = "failed".into();
                row.failed = 1;
                counts.failed += 1;
            } else {
                row.status = "unchecked".into();
                counts.unchecked += 1;
            }
            row
        })
        .collect();
    (checks, counts)
}

fn run_row(machine: &str, sample: Sample, workload: &Workload, group_size: usize) -> RunRow {
    let commits = workload.total_commits() as u64;
    let seconds = commits as f64 / sample.txns_per_s;
    let (checks, counts) = checks(true);
    RunRow {
        mode: machine.into(),
        status: "passed".into(),
        clients: workload.clients,
        concurrency: workload.clients,
        operations: workload.operations,
        commits,
        logical_payload_bytes: workload.logical_bytes(),
        measured_seconds: seconds,
        committed_txns_per_s: sample.txns_per_s,
        payload_bytes_per_s: workload.logical_bytes() as f64 / seconds,
        readiness_seconds: 0.02,
        latencies: vec![
            latency("commit", commits, sample.commit_p95, sample.commit_p99),
            latency(
                "point",
                commits * 3 - workload.clients as u64,
                sample.point_p95,
                sample.point_p99,
            ),
            latency("pin", commits * 2, 10, 20),
            latency("feed", commits, 20, 40),
            latency(
                "info",
                (workload.clients * workload.operations.div_ceil(8)) as u64,
                5,
                9,
            ),
        ],
        store: Some(StoreRow {
            store_id: "ab".repeat(16),
            head: commits,
            events: commits,
            logical_payload_bytes: workload.logical_bytes(),
            stored_frame_bytes: sample.file_bytes / 2,
            file_bytes: sample.file_bytes,
        }),
        publication: publication(group_size, commits),
        recovery: Some(RecoveryRow {
            acked_commits: commits,
            recover_seconds: sample.recover,
            restart_seconds: sample.restart.max(sample.recover),
            restored_head: commits,
            acked_prefix_present: true,
        }),
        checks,
        counts,
        errors: Vec::new(),
    }
}

fn failed_row(machine: &str, workload: &Workload) -> RunRow {
    let (checks, counts) = checks(false);
    RunRow {
        mode: machine.into(),
        status: "failed".into(),
        clients: workload.clients,
        concurrency: workload.clients,
        operations: workload.operations,
        commits: 0,
        logical_payload_bytes: 0,
        measured_seconds: 0.0,
        committed_txns_per_s: 0.0,
        payload_bytes_per_s: 0.0,
        readiness_seconds: 0.02,
        latencies: Vec::new(),
        store: None,
        publication: None,
        recovery: None,
        checks,
        counts,
        errors: vec!["synthetic commit failure".into()],
    }
}

pub(crate) fn report(
    serial: Sample,
    concurrent: Sample,
    workload: &Workload,
    binary: &Artifact,
    group_size: usize,
    work: &str,
) -> Report {
    Report {
        schema: REPORT_SCHEMA.into(),
        tool: TOOL.into(),
        status: "passed".into(),
        nonqualification: NONQUALIFICATION.into(),
        binary: binary.clone(),
        workload: workload.row(),
        group_size,
        protocol: ProtocolRow {
            version: 1,
            max_request_bytes: 9 * 1024 * 1024,
            max_response_bytes: 40 * 1024 * 1024,
            max_clients: 64,
        },
        runs: vec![
            run_row("serial", serial, workload, group_size),
            run_row("concurrent", concurrent, workload, group_size),
        ],
        comparison: None,
        baseline: None,
        counts: Counts {
            checks: 2 * CHECK_IDS.len() as u64,
            passed: 2 * CHECK_IDS.len() as u64,
            failed: 0,
            unchecked: 0,
        },
        failures: Vec::new(),
        work: work.into(),
    }
}

pub(crate) fn failed_report(
    workload: &Workload,
    binary: &Artifact,
    group_size: usize,
    work: &str,
) -> Report {
    Report {
        schema: REPORT_SCHEMA.into(),
        tool: TOOL.into(),
        status: "failed".into(),
        nonqualification: NONQUALIFICATION.into(),
        binary: binary.clone(),
        workload: workload.row(),
        group_size,
        protocol: ProtocolRow {
            version: 1,
            max_request_bytes: 9 * 1024 * 1024,
            max_response_bytes: 40 * 1024 * 1024,
            max_clients: 64,
        },
        runs: vec![
            failed_row("serial", workload),
            failed_row("concurrent", workload),
        ],
        comparison: None,
        baseline: None,
        counts: Counts {
            checks: 2 * CHECK_IDS.len() as u64,
            passed: 0,
            failed: 2,
            unchecked: 2 * CHECK_IDS.len() as u64 - 2,
        },
        failures: vec!["serial: synthetic commit failure".into()],
        work: work.into(),
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Anomaly {
    None,
    Failed,
    MissingReport,
    ForgeFingerprint,
    ForgeBinary,
    ForgeWork,
    ForgeGroup,
    NoPublication,
    WrongCount,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Behaviour {
    pub anomaly: Anomaly,
    pub fail_at: Option<usize>,
}

impl Behaviour {
    pub(crate) const fn honest() -> Self {
        Self {
            anomaly: Anomaly::None,
            fail_at: None,
        }
    }

    pub(crate) const fn anomaly(anomaly: Anomaly) -> Self {
        Self {
            anomaly,
            fail_at: None,
        }
    }
}

pub(crate) struct Synthetic {
    pub artifact: Artifact,
    pub samples: Vec<Sample>,
    pub behaviour: Behaviour,
    pub calls: Cell<usize>,
    pub log: Rc<RefCell<Vec<(Side, PathBuf)>>>,
    pub side: Side,
    pub modes: Option<(Sample, Sample)>,
}

impl Synthetic {
    pub(crate) fn new(
        side: Side,
        artifact: Artifact,
        samples: Vec<Sample>,
        behaviour: Behaviour,
        log: Rc<RefCell<Vec<(Side, PathBuf)>>>,
    ) -> Self {
        Self {
            artifact,
            samples,
            behaviour,
            calls: Cell::new(0),
            log,
            side,
            modes: None,
        }
    }
}

impl Target for Synthetic {
    fn artifact(&self) -> Artifact {
        self.artifact.clone()
    }

    fn measure(
        &self,
        parent: &Path,
        workload: &Workload,
        group_size: usize,
    ) -> Result<Measured, GoalError> {
        let index = self.calls.get();
        self.calls.set(index + 1);
        self.log
            .borrow_mut()
            .push((self.side, parent.to_path_buf()));
        if self.behaviour.fail_at == Some(index) {
            return Err(GoalError::Invalid("synthetic measurement failure".into()));
        }
        let sample = self
            .samples
            .get(index)
            .copied()
            .or_else(|| self.samples.last().copied())
            .unwrap_or_else(Sample::steady);
        std::fs::create_dir(parent)?;
        let work = parent.display().to_string();
        let (serial, concurrent) = self.modes.unwrap_or((sample, sample));
        let report = match self.behaviour.anomaly {
            Anomaly::Failed => failed_report(workload, &self.artifact, group_size, &work),
            _ => report(
                serial,
                concurrent,
                workload,
                &self.artifact,
                group_size,
                &work,
            ),
        };
        let path = parent.join("report.json");
        crate::bench_server::report::write(&path, &report)?;
        if matches!(self.behaviour.anomaly, Anomaly::MissingReport) {
            std::fs::remove_file(&path)?;
        }
        let mut measured = Measured::capture(report)?;
        match self.behaviour.anomaly {
            Anomaly::ForgeFingerprint => measured.report.workload.fingerprint = sha('0'),
            Anomaly::ForgeBinary => measured.report.binary.sha256 = sha('0'),
            Anomaly::ForgeWork => measured.report.work = "/not/the/parent".into(),
            Anomaly::ForgeGroup => measured.report.group_size = 1,
            Anomaly::WrongCount => {
                measured.report.runs[0]
                    .publication
                    .as_mut()
                    .unwrap()
                    .durable_commits = 0
            }
            Anomaly::NoPublication => {
                for run in &mut measured.report.runs {
                    run.publication = None;
                }
            }
            _ => {}
        }
        Ok(measured)
    }
}

/// Scenario shape check helper: every metric must be measured for a passed run.
pub(crate) fn mode_of(
    run: &super::super::compare::ScenarioRow,
    mode: Mode,
) -> &super::super::compare::ModeRow {
    run.modes
        .iter()
        .find(|row| row.mode == mode)
        .expect("both modes are always reported")
}

pub(crate) fn check(
    mode: &super::super::compare::ModeRow,
    metric: MetricId,
) -> &super::super::compare::MetricCheck {
    mode.checks
        .iter()
        .find(|check| check.metric == metric)
        .expect("every metric is always reported")
}
