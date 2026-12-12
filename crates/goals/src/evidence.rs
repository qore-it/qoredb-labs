//! Portable observation record. One record is an auditable campaign summary:
//! who ran it, on what data, which modes were exercised, what was measured,
//! what bounds were declared, how labels were produced, and what was verified.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::GoalError;
use crate::canonical::label_digest;
use crate::model::{TaskKey, validate_token};

mod accounting;
pub use accounting::OutcomeAccounting;
mod verification;
pub use verification::{SuiteReport, Verification};

pub const EVIDENCE_SCHEMA: &str = "qoredb-goals/evidence/v1";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    ApprovedTrace,
    RepresentativeCopy,
    SyntheticScreen,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApprovedTrace => "approved_trace",
            Self::RepresentativeCopy => "representative_copy",
            Self::SyntheticScreen => "synthetic_screen",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ColdState {
    ColdOpen,
    Mixed,
    Warm,
}

impl ColdState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ColdOpen => "cold_open",
            Self::Mixed => "mixed",
            Self::Warm => "warm",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum RunMode {
    ControlledReplay,
    ColdOpen,
    MixedSustained,
    Background,
    Recovery,
    LostAckRetry,
    CorruptInput,
    BackupRestore,
}

impl RunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ControlledReplay => "controlled_replay",
            Self::ColdOpen => "cold_open",
            Self::MixedSustained => "mixed_sustained",
            Self::Background => "background",
            Self::Recovery => "recovery",
            Self::LostAckRetry => "lost_ack_retry",
            Self::CorruptInput => "corrupt_input",
            Self::BackupRestore => "backup_restore",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LabelSource {
    /// Produced by the audited runner that also produced the evidence.
    Runner,
    /// A model or other unverified source. Rejected.
    Model,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Runner {
    pub name: String,
    pub version: String,
    /// Self-declared runner property. It is not a cryptographic attestation.
    pub audited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub profile: String,
    pub host: String,
    pub cold_state: ColdState,
    pub fs_sync: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DatasetSemantics {
    pub source_format: bool,
    pub event_sizes: bool,
    pub transaction_shape: bool,
    pub key_skew: bool,
    pub history_depth: bool,
    pub late_events: bool,
    pub deletions: bool,
    pub retention: bool,
    pub retry_ids: bool,
}

impl DatasetSemantics {
    pub fn missing(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        for (declared, name) in [
            (self.source_format, "source_format"),
            (self.event_sizes, "event_sizes"),
            (self.transaction_shape, "transaction_shape"),
            (self.key_skew, "key_skew"),
            (self.history_depth, "history_depth"),
            (self.late_events, "late_events"),
            (self.deletions, "deletions"),
            (self.retention, "retention"),
            (self.retry_ids, "retry_ids"),
        ] {
            if !declared {
                missing.push(name);
            }
        }
        missing
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    pub source_kind: SourceKind,
    /// Retained, representative application payload bytes. Never allocated,
    /// sparse, index-only or extrapolated bytes.
    pub logical_retained_bytes: u64,
    pub read_only: bool,
    pub representative_reviewed: bool,
    pub review_note: String,
    pub digest: String,
    pub semantics: DatasetSemantics,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub value: f64,
    pub unit: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BoundDirection {
    AtMost,
    AtLeast,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bound {
    pub direction: BoundDirection,
    pub limit: f64,
}

impl Bound {
    pub fn satisfied_by(self, value: f64) -> bool {
        match self.direction {
            BoundDirection::AtMost => value <= self.limit,
            BoundDirection::AtLeast => value >= self.limit,
        }
    }

    pub fn describe(self) -> String {
        match self.direction {
            BoundDirection::AtMost => format!("at most {}", self.limit),
            BoundDirection::AtLeast => format!("at least {}", self.limit),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LabeledCase {
    pub case_digest: String,
    pub label: String,
    pub source: LabelSource,
    pub observation_digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Holdout {
    pub snapshot_digest: String,
    pub case_digests: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SafetyCheck {
    pub name: String,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Accounting {
    /// Cost categories charged to this run. The set is declared, not derived.
    pub charged: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Integrity {
    pub durability_profile: String,
    pub read_verification: String,
    pub backup_verified: bool,
    pub restore_verified: bool,
    pub artifact_digests: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Boundary {
    pub qualified_profile: String,
    pub separate_failure_classes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    pub freshness: String,
    pub coverage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub schema: String,
    pub run_id: String,
    pub nomination_id: Option<String>,
    pub task: TaskKey,
    pub runner: Runner,
    pub environment: Environment,
    pub dataset: Dataset,
    pub modes: Vec<RunMode>,
    pub metrics: BTreeMap<String, Metric>,
    pub bounds: BTreeMap<String, Bound>,
    pub outcomes: OutcomeAccounting,
    pub labels: Vec<LabeledCase>,
    pub holdout: Holdout,
    pub safety: Vec<SafetyCheck>,
    pub accounting: Accounting,
    pub integrity: Integrity,
    pub boundary: Boundary,
    pub coverage: Coverage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<Verification>,
}

impl Evidence {
    pub fn metric(&self, name: &str) -> Option<&Metric> {
        self.metrics.get(name)
    }

    pub fn safety_passed(&self, name: &str) -> Option<bool> {
        self.safety
            .iter()
            .find(|check| check.name == name)
            .map(|check| check.passed)
    }

    /// Structural problems. Missing optional-but-required-by-a-gate evidence is
    /// reported by gate checks as Missing; this function catches broken records.
    pub fn validate(&self) -> Vec<String> {
        let mut issues = Vec::new();
        if self.schema != EVIDENCE_SCHEMA {
            issues.push(format!("schema must be {EVIDENCE_SCHEMA}"));
        }
        if let Err(error) = validate_token("run_id", &self.run_id) {
            issues.push(error.to_string());
        }
        if let Some(id) = &self.nomination_id
            && id.trim().is_empty()
        {
            issues.push("nomination_id is present but empty".into());
        }
        if let Err(error) = self.task.validate() {
            issues.push(error.to_string());
        }
        if self.runner.name.trim().is_empty() || self.runner.version.trim().is_empty() {
            issues.push("runner name and version must be non-empty".into());
        }
        if self.environment.profile.trim().is_empty() {
            issues.push("environment profile must be non-empty".into());
        }
        if self.environment.host.trim().is_empty() {
            issues.push("environment host must be non-empty".into());
        }
        if self.dataset.digest.trim().is_empty() {
            issues.push("dataset digest must be non-empty".into());
        }
        if self.modes.is_empty() {
            issues.push("at least one run mode is required".into());
        }
        if !has_unique_modes(&self.modes) {
            issues.push("run modes contain duplicates".into());
        }
        for (name, metric) in &self.metrics {
            if !metric.value.is_finite() {
                issues.push(format!("metric {name} is not finite"));
            }
            if metric.unit.trim().is_empty() {
                issues.push(format!("metric {name} has an empty unit"));
            }
        }
        for (name, bound) in &self.bounds {
            if !bound.limit.is_finite() {
                issues.push(format!("bound {name} is not finite"));
            }
        }
        issues.extend(self.outcomes.validate());
        if self.holdout.snapshot_digest.trim().is_empty() {
            issues.push("holdout snapshot_digest must be non-empty".into());
        }
        if self.holdout.case_digests.is_empty() {
            issues.push("holdout must contain at least one case".into());
        }
        if !has_unique_strings(&self.holdout.case_digests) {
            issues.push("holdout case_digests contain duplicates".into());
        }
        for check in &self.safety {
            if check.name.trim().is_empty() {
                issues.push("safety check name must be non-empty".into());
            }
        }
        if !has_unique_strings(
            &self
                .safety
                .iter()
                .map(|check| check.name.clone())
                .collect::<Vec<_>>(),
        ) {
            issues.push("safety check names contain duplicates".into());
        }
        if self.integrity.artifact_digests.is_empty() {
            issues.push("integrity artifact_digests must be non-empty".into());
        }
        if !has_unique_strings(&self.integrity.artifact_digests) {
            issues.push("integrity artifact_digests contain duplicates".into());
        }
        issues
    }

    /// Problems with label provenance and completeness. An empty list means the
    /// labels are internally bound to this run and cover exactly the holdout.
    pub fn label_audit_issues(&self) -> Vec<String> {
        let mut issues = Vec::new();
        if self.labels.is_empty() {
            issues.push("no runner labels are present".into());
        }
        let mut seen = std::collections::BTreeSet::new();
        for labeled in &self.labels {
            if labeled.source != LabelSource::Runner {
                issues.push(format!(
                    "case {} has label source {:?}, not runner",
                    labeled.case_digest, labeled.source
                ));
            }
            if !seen.insert(labeled.case_digest.as_str()) {
                issues.push(format!(
                    "case {} has more than one label",
                    labeled.case_digest
                ));
            }
            match label_digest(&self.run_id, &labeled.case_digest, &labeled.label) {
                Ok(expected) if expected != labeled.observation_digest => issues.push(format!(
                    "case {} label digest does not match its run/case/label",
                    labeled.case_digest
                )),
                Err(error) => issues.push(format!("cannot recompute label digest: {error}")),
                _ => {}
            }
        }
        if !self.holdout.case_digests.is_empty() {
            let holdout: std::collections::BTreeSet<&str> = self
                .holdout
                .case_digests
                .iter()
                .map(String::as_str)
                .collect();
            let labeled: std::collections::BTreeSet<&str> =
                self.labels.iter().map(|l| l.case_digest.as_str()).collect();
            for missing in holdout.difference(&labeled) {
                issues.push(format!("holdout case {missing} has no runner label"));
            }
            for extra in labeled.difference(&holdout) {
                issues.push(format!("label for {extra} is not in the holdout"));
            }
        }
        issues
    }

    pub fn has_mode(&self, mode: RunMode) -> bool {
        self.modes.contains(&mode)
    }
}

fn has_unique_modes(modes: &[RunMode]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    modes.iter().all(|mode| seen.insert(*mode))
}

fn has_unique_strings(values: &[String]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    values.iter().all(|value| seen.insert(value))
}

/// Convenience for runners constructing `Evidence`.
pub fn runner_label(
    run_id: &str,
    case_digest: &str,
    label: &str,
) -> Result<LabeledCase, GoalError> {
    Ok(LabeledCase {
        case_digest: case_digest.to_string(),
        label: label.to_string(),
        source: LabelSource::Runner,
        observation_digest: label_digest(run_id, case_digest, label)?,
    })
}
