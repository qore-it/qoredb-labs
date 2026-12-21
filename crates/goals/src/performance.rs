//! Paired, repeated local regression checks on trusted service binaries.

mod compare;
mod evidence;
mod plan;
pub(crate) mod release;
mod report;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::bench_server::process::Binary;
use crate::bench_server::report::{Artifact, Report as BenchReport};
use crate::bench_server::workload::Workload;

use super::{Cli, print_json, records, required};

pub(crate) const NONQUALIFICATION: &str = "local paired performance regression evidence only; not a production performance, multi-PB, durability or product qualification claim";

const MAX_PARENT_BYTES: usize = 107 - "/sockets/concurrent-0.sock".len();

/// Which binary produced a run. `--control` is the baseline.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Side {
    Baseline,
    Candidate,
}

impl Side {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Candidate => "candidate",
        }
    }
}

/// One captured `bench_server` report: the parsed report, its stored raw file,
/// and the digest that binds the file bytes.
pub(crate) struct Measured {
    pub report: BenchReport,
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
}

impl Measured {
    /// Reads the raw report the runner wrote and checks it against the value
    /// the runner returned. A report that is not on disk is not evidence.
    pub(crate) fn capture(report: BenchReport) -> Result<Self, GoalError> {
        let path = Path::new(&report.work).join("report.json");
        let raw = records::read_bytes(
            path.to_str()
                .ok_or_else(|| GoalError::Invalid("the report path is not UTF-8".into()))?,
        )
        .map_err(|error| {
            GoalError::Invalid(format!("preserved report {}: {error}", path.display()))
        })?;
        if raw != crate::bench_server::report::encoded(&report)? {
            return Err(GoalError::Invalid(format!(
                "preserved report {} does not match the measured report",
                path.display()
            )));
        }
        Ok(Self {
            sha256: sha256_hex(&raw),
            bytes: raw.len() as u64,
            path,
            report,
        })
    }
}

/// A trusted binary plus its measurement entry point. Tests substitute a
/// synthetic implementation so timing evidence needs no subprocess.
pub(crate) trait Target {
    fn artifact(&self) -> Artifact;
    fn measure(
        &self,
        parent: &Path,
        workload: &Workload,
        group_size: usize,
    ) -> Result<Measured, GoalError>;
}

pub(crate) struct BenchTarget<'a> {
    binary: &'a Binary,
}

impl<'a> BenchTarget<'a> {
    pub(crate) fn new(binary: &'a Binary) -> Self {
        Self { binary }
    }
}

impl Target for BenchTarget<'_> {
    fn artifact(&self) -> Artifact {
        self.binary.artifact()
    }

    fn measure(
        &self,
        parent: &Path,
        workload: &Workload,
        group_size: usize,
    ) -> Result<Measured, GoalError> {
        let report = crate::bench_server::measure(self.binary, parent, workload, group_size)?;
        Measured::capture(report)
    }
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode, GoalError> {
    let control = Binary::trust(required(cli, "control")?)?;
    let candidate = Binary::trust(required(cli, "bin")?)?;
    let (plan, artifact) = plan::load(cli.flags.get("plan").map(String::as_str))?;
    let work = fresh_work(&PathBuf::from(required(cli, "work")?))?;
    let control_target = BenchTarget::new(&control);
    let candidate_target = BenchTarget::new(&candidate);
    let outcome = compare::compare(&plan, &control_target, &candidate_target, &work)?;
    control.verify()?;
    candidate.verify()?;
    outcome.verify_files()?;
    let outcome = report::Report::new(
        &plan,
        artifact,
        control_target.artifact(),
        candidate_target.artifact(),
        outcome,
        &work,
    );
    let path = work.join("performance-report.json");
    report::write(&path, &outcome)?;
    if cli.json {
        print_json(&outcome)?;
    } else {
        report::print_human(&outcome, &path);
    }
    Ok(if outcome.status == "passed" {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn fresh_work(path: &Path) -> Result<PathBuf, GoalError> {
    let parent = path
        .parent()
        .filter(|s| !s.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    let name = path
        .file_name()
        .ok_or_else(|| GoalError::Invalid("expected a fresh measurement directory".into()))?;
    if parent.join(name).join("01/r01-candidate").as_os_str().len() > MAX_PARENT_BYTES {
        return Err(GoalError::Invalid(
            "use a shorter --work directory to fit Unix socket paths".into(),
        ));
    }
    std::fs::create_dir(path).map_err(|error| {
        GoalError::Invalid(format!(
            "--work must be a fresh directory in an existing parent: {error}"
        ))
    })?;
    let work = path.canonicalize()?;
    if work.to_str().is_none() {
        return Err(GoalError::Invalid("--work is not UTF-8".into()));
    }
    Ok(work)
}
