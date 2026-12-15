//! `bench-server`: a bounded black-box benchmark of a `qoredb serve` socket.
//! The supplied executable runs as a separate process; generated work is
//! validated by independent replay of the reported history. This is local
//! serving evidence, not multi-PB, durability, product or performance
//! qualification.
//!
//! Reusable pieces for other in-crate checks (no engine dependency):
//! - [`process::Binary`]: trusted local binary hash and change detection;
//! - [`process::SocketDir`]: private `0700` socket parent, fresh names, the
//!   107-byte Unix path bound and cleanup of its own directory;
//! - [`process::Service`]: bounded `serve` spawn, readiness line, graceful
//!   exit, kill and log capture, with cleanup on `Drop`;
//! - [`process::run_json`]: one bounded direct command that prints one JSON
//!   value (`init`/`recover`);
//! - [`protocol::Connection`]: framed client calls (`info`, `commit`, `pin`,
//!   `point`, `feed`, `shutdown`, or any raw request) with the 9 MiB request
//!   and 40 MiB reply bounds;
//! - [`protocol`] request/result types and constants;
//! - [`workload::Workload`]: deterministic generated history and fingerprint;
//! - [`replay::Verifier`]: independent feed-page replay against generated
//!   commits;
//! - [`report`]: report types, `--against` compatibility and deltas.

pub(crate) mod process;
pub(crate) mod protocol;
pub(crate) mod replay;
pub(crate) mod workload;

mod client;
pub(crate) mod report;
mod runner;

use std::path::PathBuf;
use std::process::ExitCode;

use qoredb_goals::GoalError;

use super::{Cli, print_json, read_bytes, required};

pub(crate) const RUN_DEADLINE: std::time::Duration = std::time::Duration::from_secs(900);

/// The first failed invariant in a run. Later work stops so failures stay
/// attributable to one check.
#[derive(Debug)]
pub(crate) struct Failure {
    pub check: &'static str,
    pub detail: String,
}

impl Failure {
    pub fn new(check: &'static str, detail: impl Into<String>) -> Self {
        Self {
            check,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.check, self.detail)
    }
}

impl From<Failure> for GoalError {
    fn from(failure: Failure) -> Self {
        Self::Invalid(failure.to_string())
    }
}

struct Config {
    binary: String,
    work: PathBuf,
    workload: workload::Workload,
    against: Option<String>,
    text: bool,
}

impl Config {
    fn parse(cli: &Cli) -> Result<Self, GoalError> {
        let workload = workload::Workload {
            seed: workload::SEED,
            clients: number(cli, "clients", 4)?,
            operations: number(cli, "operations", 25)?,
            payload_bytes: number(cli, "payload-bytes", 256)?,
        };
        workload.validate()?;
        Ok(Self {
            binary: required(cli, "bin")?.to_string(),
            work: PathBuf::from(required(cli, "work")?),
            workload,
            against: cli.flags.get("against").cloned(),
            text: !cli.json,
        })
    }
}

fn number(cli: &Cli, name: &str, default: usize) -> Result<usize, GoalError> {
    match cli.flags.get(name) {
        None => Ok(default),
        Some(value) => value
            .parse::<usize>()
            .map_err(|_| GoalError::Invalid(format!("--{name} must be a positive integer"))),
    }
}

pub fn run(cli: &Cli) -> Result<ExitCode, GoalError> {
    let config = Config::parse(cli)?;
    let binary = process::Binary::trust(&config.binary)?;
    let baseline = match &config.against {
        Some(path) => Some(report::baseline(
            &read_bytes(path)?,
            &config.workload,
            path,
        )?),
        None => None,
    };
    let work = fresh_work(&config.work)?;
    let sockets = process::SocketDir::create(&work)?;

    let context = runner::Context {
        binary: &binary,
        sockets: &sockets,
        work: &work,
        max_clients: config.workload.clients,
    };
    let mut runs = Vec::with_capacity(2);
    for mode in [runner::Mode::Serial, runner::Mode::Concurrent] {
        if config.text {
            eprintln!(
                "bench-server: {} run ({} clients x {} commits)",
                mode.label(),
                config.workload.clients,
                config.workload.operations
            );
        }
        runs.push(runner::run(&context, mode, &config.workload));
    }
    binary.verify()?;

    let comparison = report::compare_modes(&runs);
    let baseline = baseline.map(|base| base.delta(&runs));
    let mut report =
        report::Report::new(&binary, config.workload.row(), runs, comparison, baseline);
    report.work = work.display().to_string();
    let path = work.join("report.json");
    report::write(&path, &report)?;
    if config.text {
        report::print_human(&report, &path);
    } else {
        print_json(&report)?;
    }
    Ok(if report.status == "passed" {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn fresh_work(path: &std::path::Path) -> Result<PathBuf, GoalError> {
    std::fs::create_dir(path).map_err(|error| {
        GoalError::Invalid(format!(
            "--work must be a fresh directory in an existing parent: {error}"
        ))
    })?;
    let work = path.canonicalize()?;
    if work.as_os_str().to_str().is_none() {
        return Err(GoalError::Invalid("--work is not UTF-8".into()));
    }
    Ok(work)
}
