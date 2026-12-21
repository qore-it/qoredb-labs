//! Editable, deterministic performance plan.
//!
//! The plan names workload shapes, the repetition count, both group sizes,
//! which modes gate a verdict and one tolerance per metric. It carries no
//! paths, commands or binary overrides: unknown fields are rejected.

use std::collections::BTreeSet;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::bench_server::workload::{SEED, Workload};

pub(crate) const SCHEMA: &str = "qoredb-goals/performance-plan/v1";
pub(crate) const BUILTIN: &[u8] = include_bytes!("../../../../examples/performance.json");
pub(crate) const MAX_PLAN_BYTES: usize = 64 * 1024;
pub(crate) const MAX_SCENARIOS: usize = 8;
pub(crate) const MAX_NAME_BYTES: usize = 64;
pub(crate) const MIN_REPETITIONS: usize = 3;
pub(crate) const MAX_REPETITIONS: usize = 9;
pub(crate) const MAX_GROUP_SIZE: usize = 8;
pub(crate) const MAX_TOLERANCE_PERCENT: f64 = 20.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Serial,
    Concurrent,
}

impl Mode {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Serial => "serial",
            Self::Concurrent => "concurrent",
        }
    }
}

/// Every metric the runner can report for one mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MetricId {
    CommittedTxnsPerS,
    UsefulPayloadBytesPerS,
    CommitP95Us,
    CommitP99Us,
    PointP95Us,
    PointP99Us,
    FileBytes,
    BytesPerLogicalByte,
    RecoverSeconds,
    RestartSeconds,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
    Higher,
    Lower,
}

impl MetricId {
    pub(crate) const ALL: [Self; 10] = [
        Self::CommittedTxnsPerS,
        Self::UsefulPayloadBytesPerS,
        Self::CommitP95Us,
        Self::CommitP99Us,
        Self::PointP95Us,
        Self::PointP99Us,
        Self::FileBytes,
        Self::BytesPerLogicalByte,
        Self::RecoverSeconds,
        Self::RestartSeconds,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::CommittedTxnsPerS => "committed_txns_per_s",
            Self::UsefulPayloadBytesPerS => "useful_payload_bytes_per_s",
            Self::CommitP95Us => "commit_p95_us",
            Self::CommitP99Us => "commit_p99_us",
            Self::PointP95Us => "point_p95_us",
            Self::PointP99Us => "point_p99_us",
            Self::FileBytes => "file_bytes",
            Self::BytesPerLogicalByte => "bytes_per_logical_byte",
            Self::RecoverSeconds => "recover_seconds",
            Self::RestartSeconds => "restart_seconds",
        }
    }

    pub(crate) const fn direction(self) -> Direction {
        match self {
            Self::CommittedTxnsPerS | Self::UsefulPayloadBytesPerS => Direction::Higher,
            _ => Direction::Lower,
        }
    }

    pub(crate) const fn unit(self) -> &'static str {
        match self {
            Self::CommittedTxnsPerS => "txn/s",
            Self::UsefulPayloadBytesPerS => "B/s",
            Self::CommitP95Us | Self::CommitP99Us | Self::PointP95Us | Self::PointP99Us => "us",
            Self::FileBytes => "bytes",
            Self::BytesPerLogicalByte => "x logical",
            Self::RecoverSeconds | Self::RestartSeconds => "s",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MetricPlan {
    pub id: MetricId,
    /// Allowed change against the baseline median, in percent of the baseline.
    pub tolerance_percent: f64,
    /// Smallest absolute change that can count as a regression or improvement.
    /// Requires the relative tolerance and this band to be exceeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub noise_floor: Option<f64>,
    /// Absolute local floor for a higher-is-better metric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<f64>,
    /// Absolute local ceiling for a lower-is-better metric.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scenario {
    pub name: String,
    pub clients: usize,
    pub operations: usize,
    pub payload_bytes: usize,
}

impl Scenario {
    pub(crate) fn workload(&self) -> Workload {
        Workload {
            seed: SEED,
            clients: self.clients,
            operations: self.operations,
            payload_bytes: self.payload_bytes,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub schema: String,
    pub name: String,
    pub repetitions: usize,
    pub baseline_group_size: usize,
    pub candidate_group_size: usize,
    pub gated_modes: Vec<Mode>,
    pub scenarios: Vec<Scenario>,
    pub metrics: Vec<MetricPlan>,
}

/// Which plan bytes were used. `--plan` replaces the built-in plan.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Artifact {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub builtin: bool,
}

pub(crate) fn load(path: Option<&str>) -> Result<(Plan, Artifact), GoalError> {
    let (bytes, label, builtin) = match path {
        Some(path) => (read_plan(path)?, path.to_string(), false),
        None => (BUILTIN.to_vec(), "<built-in>".to_string(), true),
    };
    let plan = parse(&bytes).map_err(|error| match error {
        GoalError::Json(error) => GoalError::Invalid(format!("{label}: {error}")),
        other => GoalError::Invalid(format!("{label}: {other}")),
    })?;
    plan.validate()?;
    Ok((
        plan,
        Artifact {
            path: label,
            sha256: sha256_hex(&bytes),
            bytes: bytes.len() as u64,
            builtin,
        },
    ))
}

fn read_plan(path: &str) -> Result<Vec<u8>, GoalError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_PLAN_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PLAN_BYTES {
        return Err(GoalError::Invalid(format!(
            "{path}: plan exceeds {MAX_PLAN_BYTES} bytes"
        )));
    }
    Ok(bytes)
}

pub(super) fn parse(bytes: &[u8]) -> Result<Plan, GoalError> {
    let plan: Plan = serde_json::from_slice(bytes)?;
    if plan.schema != SCHEMA {
        return Err(GoalError::Invalid(format!(
            "plan schema {:?} is not {SCHEMA}",
            plan.schema
        )));
    }
    Ok(plan)
}

fn name_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Some("a name must be 1..=64 bytes");
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Some("a name allows only lowercase letters, digits, '-' and '_'");
    }
    None
}

impl Plan {
    pub(crate) fn validate(&self) -> Result<(), GoalError> {
        if let Some(problem) = name_problem(&self.name) {
            return Err(GoalError::Invalid(format!(
                "plan name {:?}: {problem}",
                self.name
            )));
        }
        if self.repetitions < MIN_REPETITIONS
            || self.repetitions > MAX_REPETITIONS
            || self.repetitions.is_multiple_of(2)
        {
            return Err(GoalError::Invalid(format!(
                "repetitions must be odd and {MIN_REPETITIONS}..={MAX_REPETITIONS}"
            )));
        }
        for (label, size) in [
            ("baseline_group_size", self.baseline_group_size),
            ("candidate_group_size", self.candidate_group_size),
        ] {
            if !(1..=MAX_GROUP_SIZE).contains(&size) {
                return Err(GoalError::Invalid(format!(
                    "{label} must be 1..={MAX_GROUP_SIZE}"
                )));
            }
        }
        if self.scenarios.is_empty() || self.scenarios.len() > MAX_SCENARIOS {
            return Err(GoalError::Invalid(format!(
                "scenarios must be 1..={MAX_SCENARIOS}"
            )));
        }
        let mut names = BTreeSet::new();
        for scenario in &self.scenarios {
            if let Some(problem) = name_problem(&scenario.name) {
                return Err(GoalError::Invalid(format!(
                    "scenario name {:?}: {problem}",
                    scenario.name
                )));
            }
            if !names.insert(scenario.name.as_str()) {
                return Err(GoalError::Invalid(format!(
                    "scenario name {:?} is used twice",
                    scenario.name
                )));
            }
            scenario.workload().validate().map_err(|error| {
                GoalError::Invalid(format!("scenario {:?}: {error}", scenario.name))
            })?;
        }
        if self.gated_modes.is_empty() {
            return Err(GoalError::Invalid("gated_modes must not be empty".into()));
        }
        let mut gated = BTreeSet::new();
        for mode in &self.gated_modes {
            if !gated.insert(*mode) {
                return Err(GoalError::Invalid(format!(
                    "mode {:?} is gated twice",
                    mode.label()
                )));
            }
        }
        if !gated.contains(&Mode::Concurrent) {
            return Err(GoalError::Invalid(
                "gated_modes must include concurrent; a serial-only gate can pass with the snapshot path broken"
                    .into(),
            ));
        }
        self.validate_metrics()
    }

    fn validate_metrics(&self) -> Result<(), GoalError> {
        if self.metrics.len() != MetricId::ALL.len() {
            return Err(GoalError::Invalid(format!(
                "metrics must list each of the {} metrics once",
                MetricId::ALL.len()
            )));
        }
        let mut seen = BTreeSet::new();
        for metric in &self.metrics {
            if !seen.insert(metric.id) {
                return Err(GoalError::Invalid(format!(
                    "metric {} is listed twice",
                    metric.id.label()
                )));
            }
            if !metric.tolerance_percent.is_finite()
                || metric.tolerance_percent <= 0.0
                || metric.tolerance_percent > MAX_TOLERANCE_PERCENT
            {
                return Err(GoalError::Invalid(format!(
                    "metric {}: tolerance_percent must be > 0 and <= {MAX_TOLERANCE_PERCENT}",
                    metric.id.label()
                )));
            }
            match metric.id.direction() {
                Direction::Higher => {
                    if metric.cap.is_some() {
                        return Err(GoalError::Invalid(format!(
                            "metric {} is higher-is-better; use a floor, not a cap",
                            metric.id.label()
                        )));
                    }
                    check_bound(metric.id.label(), "floor", metric.floor)?;
                }
                Direction::Lower => {
                    if metric.floor.is_some() {
                        return Err(GoalError::Invalid(format!(
                            "metric {} is lower-is-better; use a cap, not a floor",
                            metric.id.label()
                        )));
                    }
                    check_bound(metric.id.label(), "cap", metric.cap)?;
                }
            }
            match metric.noise_floor {
                Some(value) if value.is_finite() && value >= 0.0 => {}
                Some(_) => {
                    return Err(GoalError::Invalid(format!(
                        "metric {}: noise_floor must be a finite value >= 0",
                        metric.id.label()
                    )));
                }
                None => {}
            }
        }
        if seen.len() != MetricId::ALL.len() {
            return Err(GoalError::Invalid("metrics must name every metric".into()));
        }
        Ok(())
    }
}

fn check_bound(metric: &str, kind: &str, value: Option<f64>) -> Result<(), GoalError> {
    match value {
        None => Ok(()),
        Some(value) if value.is_finite() && value > 0.0 => Ok(()),
        Some(_) => Err(GoalError::Invalid(format!(
            "metric {metric}: {kind} must be a finite value > 0"
        ))),
    }
}
