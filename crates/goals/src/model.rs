//! Model nominations. A nomination describes a candidate policy change and the
//! evidence plan; it has no field a model could use to declare an outcome.
//! `deny_unknown_fields` means an outcome-shaped field is a parse error.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::GoalError;

pub const NOMINATION_SCHEMA: &str = "qoredb-goals/nomination/v1";

/// The fixed unit of optimisation: a task and the failure family under study.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct TaskKey {
    pub task: String,
    pub failure_family: String,
}

impl TaskKey {
    pub fn new(task: impl Into<String>, failure_family: impl Into<String>) -> Self {
        Self {
            task: task.into(),
            failure_family: failure_family.into(),
        }
    }

    pub fn validate(&self) -> Result<(), GoalError> {
        validate_token("task", &self.task)?;
        validate_token("failure_family", &self.failure_family)
    }

    pub fn slug(&self) -> String {
        format!("{}__{}", self.task, self.failure_family)
    }
}

/// File and identifier safety: the archive uses task/failure-family names in
/// paths, so only these ASCII characters are accepted.
pub fn validate_token(label: &str, value: &str) -> Result<(), GoalError> {
    if value.is_empty() || value == "." || value == ".." {
        return Err(GoalError::Invalid(format!("{label} must be non-empty")));
    }
    if value.len() > 120 {
        return Err(GoalError::Invalid(format!(
            "{label} must be at most 120 characters"
        )));
    }
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(GoalError::Invalid(format!(
            "{label} may contain only ASCII letters, digits, '.', '-' and '_'"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelIdentity {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

/// The model-controllable parts of a policy. Any one may change; at least one
/// must be present for a nomination to be meaningful.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PolicyChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranking: Option<String>,
    #[serde(default)]
    pub weights: BTreeMap<String, f64>,
}

impl PolicyChange {
    pub fn is_empty(&self) -> bool {
        self.prompt.as_deref().is_none_or(str::is_empty)
            && self.skills.is_empty()
            && self.retrieval.as_deref().is_none_or(str::is_empty)
            && self.ranking.as_deref().is_none_or(str::is_empty)
            && self.weights.is_empty()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PredictedEffect {
    pub metric: String,
    pub direction: Direction,
    pub minimum_relative: f64,
}

/// A candidate experiment. The model picks the change and names the evidence it
/// expects to move. It does not supply observations, labels, costs or decisions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Nomination {
    pub schema: String,
    pub id: String,
    pub task: TaskKey,
    pub model: ModelIdentity,
    pub change: PolicyChange,
    pub hypothesis: String,
    pub predicted_effect: PredictedEffect,
    #[serde(default)]
    pub training_case_digests: Vec<String>,
    #[serde(default)]
    pub holdout_case_digests: Vec<String>,
    #[serde(default)]
    pub memory_run_ids: Vec<String>,
}

impl Nomination {
    pub fn validate(&self) -> Result<(), GoalError> {
        if self.schema != NOMINATION_SCHEMA {
            return Err(GoalError::Invalid(format!(
                "nomination schema must be {NOMINATION_SCHEMA}"
            )));
        }
        validate_token("nomination id", &self.id)?;
        self.task.validate()?;
        if self.model.name.trim().is_empty() || self.model.version.trim().is_empty() {
            return Err(GoalError::Invalid(
                "model name and version must be non-empty".into(),
            ));
        }
        if self.change.is_empty() {
            return Err(GoalError::Invalid(
                "nomination change must contain a prompt, skill, retrieval, ranking or weight"
                    .into(),
            ));
        }
        if self.hypothesis.trim().is_empty() {
            return Err(GoalError::Invalid("hypothesis must be non-empty".into()));
        }
        if !self.predicted_effect.minimum_relative.is_finite()
            || self.predicted_effect.minimum_relative < 0.0
        {
            return Err(GoalError::Invalid(
                "predicted_effect.minimum_relative must be finite and >= 0".into(),
            ));
        }
        if self.predicted_effect.metric.trim().is_empty() {
            return Err(GoalError::Invalid(
                "predicted_effect.metric must be non-empty".into(),
            ));
        }
        if self.holdout_case_digests.is_empty() {
            return Err(GoalError::Invalid(
                "a fresh holdout must contain at least one case".into(),
            ));
        }
        reject_duplicates("training_case_digests", &self.training_case_digests)?;
        reject_duplicates("holdout_case_digests", &self.holdout_case_digests)?;
        reject_duplicates("memory_run_ids", &self.memory_run_ids)?;
        for digest in self
            .training_case_digests
            .iter()
            .chain(&self.holdout_case_digests)
        {
            if digest.trim().is_empty() {
                return Err(GoalError::Invalid(
                    "case digests must be non-empty strings".into(),
                ));
            }
        }
        for id in &self.memory_run_ids {
            validate_token("memory run id", id)?;
        }
        Ok(())
    }
}

fn reject_duplicates(label: &str, values: &[String]) -> Result<(), GoalError> {
    let mut seen = std::collections::BTreeSet::new();
    for value in values {
        if !seen.insert(value) {
            return Err(GoalError::Invalid(format!(
                "{label} contains duplicate {value}"
            )));
        }
    }
    Ok(())
}
