//! Operator decisions about architecture hypotheses, separate from promotion.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::archive::Observation;
use crate::canonical::{is_sha256, sha256_hex};
use crate::{ArchitectureChange, Archive, ArchiveEntry, GoalError, TaskKey};

pub(crate) const KIND: &str = "architecture_decision";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Equivalent,
    Pivot,
    Blocked,
    Refine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revisit {
    pub previous_run: String,
    pub changed_assumption: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignNote {
    pub schema: String,
    pub task: TaskKey,
    pub hypothesis: String,
    pub prior_art: Vec<String>,
    pub change: ArchitectureChange,
    pub evidence_sha256: String,
    pub disposition: Disposition,
    pub finding: String,
    pub reopen_if: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revisit: Option<Revisit>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DesignEntry {
    pub sequence: u64,
    pub run_id: String,
    pub note: DesignNote,
}

fn invalid(message: &str) -> GoalError {
    GoalError::Invalid(message.into())
}

impl DesignNote {
    fn validate(&self) -> Result<(), GoalError> {
        self.task.validate()?;
        self.change.validate()?;
        if self.schema != "qoredb-goals/design/v1" || !is_sha256(&self.evidence_sha256) {
            return Err(invalid("invalid design schema or evidence digest"));
        }
        if self.prior_art.is_empty()
            || self.prior_art.iter().any(|text| text.trim().is_empty())
            || self.hypothesis.trim().is_empty()
            || self.finding.trim().is_empty()
            || self.reopen_if.trim().is_empty()
        {
            return Err(invalid(
                "design needs prior art, hypothesis, finding and reopening condition",
            ));
        }
        if self
            .revisit
            .as_ref()
            .is_some_and(|r| r.changed_assumption.trim().is_empty())
        {
            return Err(invalid("revisiting a design needs a changed assumption"));
        }
        Ok(())
    }

    pub fn check_inputs(&self, plan: &[u8], evidence: &[u8]) -> Result<(), GoalError> {
        self.validate()?;
        if plan.is_empty()
            || plan.iter().all(u8::is_ascii_whitespace)
            || sha256_hex(plan) != self.change.plan_sha256
        {
            return Err(invalid("missing or mismatched design plan"));
        }
        if evidence.is_empty()
            || evidence.iter().all(u8::is_ascii_whitespace)
            || sha256_hex(evidence) != self.evidence_sha256
            || evidence == plan
        {
            return Err(invalid("missing, reused or mismatched design evidence"));
        }
        Ok(())
    }

    fn observation(&self) -> Observation {
        Observation {
            task: self.task.clone(),
            artifacts_sha256: BTreeMap::from([
                ("plan".into(), self.change.plan_sha256.clone()),
                ("evidence".into(), self.evidence_sha256.clone()),
            ]),
            blockers: if self.disposition == Disposition::Blocked {
                vec![self.finding.clone()]
            } else {
                vec![]
            },
            details: serde_json::json!({
                "kind": KIND, "note": self, "qualification_evidence": false,
            }),
        }
    }
}

#[derive(Default)]
struct Lineage {
    latest: Option<String>,
    evidence: BTreeSet<String>,
}

impl Lineage {
    fn check(&self, note: &DesignNote) -> Result<(), GoalError> {
        if note.revisit.as_ref().map(|r| &r.previous_run) != self.latest.as_ref() {
            return Err(invalid(
                "revisit must cite the latest design for this task and failure family",
            ));
        }
        if self.evidence.contains(&note.evidence_sha256) {
            return Err(invalid(
                "revisit needs new evidence, not a relabelled result",
            ));
        }
        Ok(())
    }
}

impl Archive {
    pub fn designs(&self) -> Result<Vec<DesignEntry>, GoalError> {
        let mut history = Vec::new();
        let mut lines = BTreeMap::<TaskKey, Lineage>::new();
        for entry in self.entries()? {
            let ArchiveEntry::Observation(run) = entry else {
                continue;
            };
            let details = &run.observation.details;
            if details["kind"] != KIND {
                continue;
            }
            let note: DesignNote = serde_json::from_value(details["note"].clone())?;
            note.validate()?;
            if run.observation != note.observation() {
                return Err(invalid("design does not match the archived observation"));
            }
            let line = lines.entry(note.task.clone()).or_default();
            line.check(&note)?;
            line.latest = Some(run.run_id.clone());
            line.evidence.insert(note.evidence_sha256.clone());
            history.push(DesignEntry {
                sequence: run.sequence,
                run_id: run.run_id,
                note,
            });
        }
        Ok(history)
    }

    pub fn record_design(
        &mut self,
        note: DesignNote,
        plan: &[u8],
        evidence: &[u8],
    ) -> Result<DesignEntry, GoalError> {
        note.check_inputs(plan, evidence)?;
        let mut line = Lineage::default();
        for entry in self.designs()? {
            if entry.note == note {
                return Ok(entry);
            }
            if entry.note.task == note.task {
                line.latest = Some(entry.run_id);
                line.evidence.insert(entry.note.evidence_sha256);
            }
        }
        line.check(&note)?;
        let run = self.append_observation(note.observation())?;
        Ok(DesignEntry {
            sequence: run.sequence,
            run_id: run.run_id,
            note,
        })
    }
}
