use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{ARCHIVE_SCHEMA, Archive, ArchiveEntry};
use crate::canonical::{digest_of, is_sha256};
use crate::model::validate_token;
use crate::{GoalError, TaskKey};

/// An operator checkpoint, not promotion evidence or research memory.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub task: TaskKey,
    pub artifacts_sha256: BTreeMap<String, String>,
    pub blockers: Vec<String>,
    pub details: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ObservationRun {
    pub schema: String,
    pub sequence: u64,
    pub run_id: String,
    pub observation: Observation,
}

impl Observation {
    fn run_id(&self) -> Result<String, GoalError> {
        self.task.validate()?;
        if !self.details.is_object() || self.artifacts_sha256.is_empty() {
            return Err(GoalError::Invalid(
                "observation requires an object and at least one artifact digest".into(),
            ));
        }
        for (name, digest) in &self.artifacts_sha256 {
            validate_token("observation artifact name", name)?;
            if !is_sha256(digest) {
                return Err(GoalError::Invalid(format!(
                    "observation artifact {name} has no lowercase SHA-256 digest"
                )));
            }
        }
        Ok(format!("observation-{}", digest_of(self)?))
    }
}

impl ObservationRun {
    pub(super) fn validate(&self) -> Result<(), GoalError> {
        if self.observation.run_id()? != self.run_id {
            return Err(GoalError::Invalid(
                "observation contents do not match the recorded run id".into(),
            ));
        }
        Ok(())
    }
}

impl Archive {
    pub fn record_observation(
        &mut self,
        observation: Observation,
    ) -> Result<ObservationRun, GoalError> {
        if observation
            .details
            .get("kind")
            .and_then(serde_json::Value::as_str)
            == Some(crate::discovery::KIND)
        {
            return Err(GoalError::Invalid(
                "use record_design for architecture decisions".into(),
            ));
        }
        self.append_observation(observation)
    }

    pub(crate) fn append_observation(
        &mut self,
        observation: Observation,
    ) -> Result<ObservationRun, GoalError> {
        let run_id = observation.run_id()?;
        let entries = self.entries()?;
        if let Some(entry) = entries.iter().find(|entry| entry.run_id() == run_id) {
            if let ArchiveEntry::Observation(run) = entry
                && run.observation == observation
            {
                return Ok((**run).clone());
            }
            return Err(GoalError::Invalid(format!("run {run_id} already exists")));
        }
        let run = ObservationRun {
            schema: ARCHIVE_SCHEMA.into(),
            sequence: entries.len() as u64 + 1,
            run_id,
            observation,
        };
        self.publish(&ArchiveEntry::Observation(Box::new(run.clone())))?;
        Ok(run)
    }
}
