//! One benchmark mode: a fresh store, one serving process, measured clients,
//! full replay, graceful restart, unclean kill and recovery.

use std::collections::BTreeMap;
use std::path::Path;

use super::Failure;
use super::client;
use super::process::{Binary, SocketDir};
use super::replay::Ack;
use super::report::{CheckRow, Counts, LatencyRow, RecoveryRow, RunRow, StoreRow};
use super::workload::Workload;

mod execute;

pub(crate) const CHECK_IDS: &[&str] = &[
    "init",
    "serve.ready",
    "serve.identity",
    "warmup",
    "writes.acks",
    "writes.sequence",
    "reads.pinned",
    "reads.stale",
    "feed.live",
    "state.sequence",
    "feed.replay",
    "state.payloads",
    "state.absence",
    "shutdown",
    "restart.acked_prefix",
    "recover.command",
    "recovery.acked_prefix",
    "client.thread",
    "run.deadline",
];

const OP_KINDS: &[&str] = &["commit", "pin", "point", "feed", "info"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Serial,
    Concurrent,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Serial => "serial",
            Self::Concurrent => "concurrent",
        }
    }

    fn serial(self) -> bool {
        matches!(self, Self::Serial)
    }
}

pub struct Context<'a> {
    pub binary: &'a Binary,
    pub sockets: &'a SocketDir,
    pub work: &'a Path,
    pub max_clients: usize,
    pub group_size: usize,
}

struct Checks {
    rows: BTreeMap<&'static str, CheckRow>,
}

impl Checks {
    fn new() -> Self {
        Self {
            rows: BTreeMap::new(),
        }
    }

    fn row(&mut self, id: &'static str) -> &mut CheckRow {
        self.rows.entry(id).or_insert_with(|| CheckRow::new(id))
    }

    fn pass(&mut self, id: &'static str) {
        self.row(id).passed += 1;
    }

    fn add(&mut self, id: &'static str, count: u64) {
        self.row(id).passed += count;
    }

    fn fail(&mut self, id: &'static str, detail: &str) {
        let row = self.row(id);
        row.failed += 1;
        if row.detail.is_empty() {
            row.detail = detail.to_string();
        }
    }

    fn ok(&self, id: &'static str) -> bool {
        self.rows
            .get(id)
            .is_some_and(|row| row.failed == 0 && row.passed > 0)
    }

    fn finish(self) -> Vec<CheckRow> {
        let mut rows = Vec::new();
        for id in CHECK_IDS {
            match self.rows.get(id) {
                Some(row) => {
                    let mut row = row.clone();
                    row.status = if row.failed > 0 {
                        "failed".into()
                    } else if row.passed > 0 {
                        "passed".into()
                    } else {
                        "unchecked".into()
                    };
                    rows.push(row);
                }
                None => {
                    let mut row = CheckRow::new(id);
                    row.status = "unchecked".into();
                    row.detail = "not executed".into();
                    rows.push(row);
                }
            }
        }
        rows
    }
}

struct Session {
    mode: Mode,
    checks: Checks,
    errors: Vec<String>,
    latencies: BTreeMap<String, Vec<u64>>,
    acked: Vec<Ack>,
    readiness_seconds: f64,
    measured_seconds: f64,
    recover_seconds: Option<f64>,
    restart_seconds: Option<f64>,
    store: Option<StoreRow>,
    publication: Option<super::report::Publication>,
    restored_head: u64,
}

impl Session {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            checks: Checks::new(),
            errors: Vec::new(),
            latencies: BTreeMap::new(),
            acked: Vec::new(),
            readiness_seconds: 0.0,
            measured_seconds: 0.0,
            recover_seconds: None,
            restart_seconds: None,
            store: None,
            publication: None,
            restored_head: 0,
        }
    }

    fn record(&mut self, failure: Failure) {
        self.checks.fail(failure.check, &failure.detail);
        if self.errors.len() < 32 && !self.errors.contains(&failure.detail) {
            self.errors.push(failure.detail);
        }
    }

    fn merge(&mut self, outcome: client::Outcome) {
        self.acked.extend(outcome.acks);
        for (op, samples) in outcome.latencies {
            self.latencies
                .entry(op.to_string())
                .or_default()
                .push(samples);
        }
        for (id, count) in outcome.passes {
            self.checks.add(id, count);
        }
    }
}

pub fn run(context: &Context, mode: Mode, workload: &Workload) -> RunRow {
    let mut session = Session::new(mode);
    if let Err(failure) = execute::run(&mut session, context, workload) {
        session.record(failure);
    }
    finish(session, workload)
}

fn finish(session: Session, workload: &Workload) -> RunRow {
    let acked_prefix_present =
        session.checks.ok("restart.acked_prefix") && session.checks.ok("recovery.acked_prefix");
    let checks = session.checks.finish();
    let counts = counts(&checks);
    let commits = session.acked.len() as u64;
    let payload_bytes: u64 = session
        .acked
        .iter()
        .map(|ack| ack.payload.len() as u64)
        .sum();
    let seconds = session.measured_seconds.max(f64::MIN_POSITIVE);
    let latencies = OP_KINDS
        .iter()
        .filter_map(|op| {
            session
                .latencies
                .get(*op)
                .map(|samples| super::report::summarize(op, samples))
        })
        .collect::<Vec<LatencyRow>>();
    RunRow {
        mode: session.mode.label().to_string(),
        status: if counts.failed == 0 && counts.unchecked == 0 {
            "passed".into()
        } else {
            "failed".into()
        },
        clients: workload.clients,
        concurrency: workload.clients,
        operations: workload.operations,
        commits,
        logical_payload_bytes: payload_bytes,
        measured_seconds: session.measured_seconds,
        committed_txns_per_s: commits as f64 / seconds,
        payload_bytes_per_s: payload_bytes as f64 / seconds,
        readiness_seconds: session.readiness_seconds,
        latencies,
        store: session.store,
        publication: session.publication,
        recovery: session.recover_seconds.map(|recover_seconds| RecoveryRow {
            acked_commits: commits,
            recover_seconds,
            restart_seconds: session.restart_seconds.unwrap_or(0.0),
            restored_head: session.restored_head,
            acked_prefix_present,
        }),
        checks,
        counts,
        errors: session.errors,
    }
}

fn counts(checks: &[CheckRow]) -> Counts {
    let mut counts = Counts::default();
    for check in checks {
        counts.checks += 1;
        match check.status.as_str() {
            "passed" => counts.passed += 1,
            "failed" => counts.failed += 1,
            _ => counts.unchecked += 1,
        }
    }
    counts
}
