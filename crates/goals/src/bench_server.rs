//! Independent, bounded service measurements. Not product qualification.

pub(crate) mod frame_inventory;
pub(crate) mod matched;
pub(crate) mod placement;
pub(crate) mod process;
pub(crate) mod protocol;
pub(crate) mod replay;
pub(crate) mod workload;

mod client;
pub(crate) mod report;
mod runner;
#[cfg(test)]
pub(crate) use runner::CHECK_IDS;

use std::path::{Path, PathBuf};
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
    group_size: usize,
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
            group_size: number(cli, "group-size", 1)?,
            against: cli.flags.get("against").cloned(),
            text: !cli.json,
        })
    }
}

pub(crate) fn number(cli: &Cli, name: &str, default: usize) -> Result<usize, GoalError> {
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
    let report = run_sample(
        &binary,
        &config.work,
        &config.workload,
        config.group_size,
        baseline,
        config.text,
    )?;
    let path = Path::new(&report.work).join("report.json");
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

pub(crate) fn measure(
    binary: &process::Binary,
    work: &Path,
    workload: &workload::Workload,
    group_size: usize,
) -> Result<report::Report, GoalError> {
    run_sample(binary, work, workload, group_size, None, false)
}

fn run_sample(
    binary: &process::Binary,
    path: &Path,
    workload: &workload::Workload,
    group_size: usize,
    baseline: Option<report::BaselineSource>,
    text: bool,
) -> Result<report::Report, GoalError> {
    workload.validate()?;
    if !(1..=8).contains(&group_size) {
        return Err(GoalError::Invalid("--group-size must be 1..=8".into()));
    }
    let work = fresh_work(path)?;
    let sockets = process::SocketDir::create(&work)?;

    let context = runner::Context {
        binary,
        sockets: &sockets,
        work: &work,
        max_clients: workload.clients,
        group_size,
    };
    let mut runs = Vec::with_capacity(2);
    for mode in [runner::Mode::Serial, runner::Mode::Concurrent] {
        if text {
            eprintln!(
                "bench-server: {} run ({} clients x {} commits)",
                mode.label(),
                workload.clients,
                workload.operations
            );
        }
        runs.push(runner::run(&context, mode, workload));
    }
    binary.verify()?;

    let comparison = report::compare_modes(&runs);
    let baseline = baseline.map(|base| base.delta(&runs));
    let mut report = report::Report::new(binary, workload.row(), runs, comparison, baseline);
    report.group_size = group_size;
    report.work = work.display().to_string();
    let path = work.join("report.json");
    report::write(&path, &report)?;
    Ok(report)
}

pub(crate) fn fresh_work(path: &std::path::Path) -> Result<PathBuf, GoalError> {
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
