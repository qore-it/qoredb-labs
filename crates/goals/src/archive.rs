//! Append-only archive with separate promotion records and observations.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::GoalError;
use crate::compare::{ComparisonReport, Decision, RoundContext};
use crate::evidence::Evidence;
use crate::gate::Assessment;
use crate::model::{Nomination, TaskKey, validate_token};

#[path = "archive_log.rs"]
mod log;
#[path = "archive_observation.rs"]
mod observation;
pub use observation::{Observation, ObservationRun};

use log::{
    LOCK_FILE, acquire_lock, check_append_budget, ensure_existing_dir, invalid,
    policy_pin_from_entries, prepare_root, read_entries, sync_dir, validate_evidence_assessment,
};

pub const ARCHIVE_SCHEMA: &str = "qoredb-goals/archive/v2";
pub const ARCHIVE_MARKER: &str = "qoredb-goals/archive/v2\n";
const MARKER_FILE: &str = "archive.marker";
const RUNS_DIR: &str = "runs";

macro_rules! ensure {
    ($condition:expr, $message:expr) => {
        if !$condition {
            return Err(invalid($message));
        }
    };
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Champion {
    pub task: TaskKey,
    pub run_id: String,
    pub nomination_id: Option<String>,
    pub gate_id: String,
    pub gate_digest: String,
    pub policy_digest: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SeedRun {
    pub schema: String,
    pub sequence: u64,
    pub run_id: String,
    pub task: TaskKey,
    pub gate_id: String,
    pub gate_digest: String,
    pub evidence: Evidence,
    pub assessment: Assessment,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RoundRun {
    pub schema: String,
    pub sequence: u64,
    pub run_id: String,
    pub task: TaskKey,
    pub gate_id: String,
    pub gate_digest: String,
    pub policy_digest: String,
    pub nomination: Nomination,
    pub incumbent: Evidence,
    pub challenger: Evidence,
    pub incumbent_assessment: Assessment,
    pub challenger_assessment: Assessment,
    pub comparison: ComparisonReport,
    pub decision: Decision,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArchiveEntry {
    Seed(Box<SeedRun>),
    Round(Box<RoundRun>),
    Observation(Box<ObservationRun>),
}

impl ArchiveEntry {
    pub fn sequence(&self) -> u64 {
        match self {
            Self::Seed(run) => run.sequence,
            Self::Round(run) => run.sequence,
            Self::Observation(run) => run.sequence,
        }
    }

    pub fn run_id(&self) -> &str {
        match self {
            Self::Seed(run) => &run.run_id,
            Self::Round(run) => &run.run_id,
            Self::Observation(run) => &run.run_id,
        }
    }

    pub fn task(&self) -> &TaskKey {
        match self {
            Self::Seed(run) => &run.task,
            Self::Round(run) => &run.task,
            Self::Observation(run) => &run.observation.task,
        }
    }

    fn schema(&self) -> &str {
        match self {
            Self::Seed(run) => &run.schema,
            Self::Round(run) => &run.schema,
            Self::Observation(run) => &run.schema,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChampionView {
    pub run_id: String,
    pub nomination_id: Option<String>,
    pub gate_id: String,
    pub gate_digest: String,
    pub policy_digest: Option<String>,
    pub evidence: Evidence,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RoundDraft {
    pub task: TaskKey,
    pub gate_id: String,
    pub gate_digest: String,
    pub policy_digest: String,
    pub nomination: Nomination,
    pub incumbent: Evidence,
    pub challenger: Evidence,
    pub incumbent_assessment: Assessment,
    pub challenger_assessment: Assessment,
    pub comparison: ComparisonReport,
    pub decision: Decision,
}

#[derive(Debug)]
pub struct Archive {
    root: PathBuf,
    lock: File,
}

impl Drop for Archive {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl Archive {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, GoalError> {
        let root = root.as_ref().to_path_buf();
        ensure_existing_dir(&root)?;
        let lock = acquire_lock(&root)?;
        let archive = Self { root, lock };
        archive.entries()?;
        Ok(archive)
    }

    pub fn init(root: impl AsRef<Path>) -> Result<Self, GoalError> {
        let root = root.as_ref().to_path_buf();
        prepare_root(&root)?;
        let lock = acquire_lock(&root)?;
        let archive = Self { root, lock };
        for item in fs::read_dir(&archive.root)? {
            let item = item?;
            if item.file_name() == LOCK_FILE {
                continue;
            }
            return Err(invalid(format!(
                "archive root is not empty: {}",
                item.file_name().to_string_lossy()
            )));
        }
        fs::create_dir(archive.runs_path())?;
        let marker = archive.root.join(MARKER_FILE);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)?;
        file.write_all(ARCHIVE_MARKER.as_bytes())?;
        file.sync_all()?;
        sync_dir(&archive.root)?;
        archive.entries()?;
        Ok(archive)
    }

    pub fn open_or_init(root: impl AsRef<Path>) -> Result<Self, GoalError> {
        let root = root.as_ref();
        let initialized = fs::symlink_metadata(root)
            .map(|meta| meta.is_dir() && root.join(MARKER_FILE).exists())
            .unwrap_or(false);
        if initialized {
            Self::open(root)
        } else {
            Self::init(root)
        }
    }

    fn runs_path(&self) -> PathBuf {
        self.root.join(RUNS_DIR)
    }

    pub fn entries(&self) -> Result<Vec<ArchiveEntry>, GoalError> {
        let marker = self.root.join(MARKER_FILE);
        let meta = fs::symlink_metadata(&marker)?;
        ensure!(
            !meta.file_type().is_symlink() && meta.is_file(),
            "archive marker is not a regular file"
        );
        ensure!(
            meta.len() == ARCHIVE_MARKER.len() as u64
                && fs::read(&marker)? == ARCHIVE_MARKER.as_bytes(),
            "archive marker version does not match"
        );
        let runs = self.runs_path();
        let meta = fs::symlink_metadata(&runs)?;
        ensure!(
            !meta.file_type().is_symlink() && meta.is_dir(),
            "archive runs path is not a real directory"
        );

        read_entries(&runs)
    }

    pub fn champion_view(&self, task: &TaskKey) -> Result<Option<ChampionView>, GoalError> {
        task.validate()?;
        let mut champion = None;
        for entry in self.entries()? {
            if entry.task() != task {
                continue;
            }
            champion = match entry {
                ArchiveEntry::Seed(run) => Some(ChampionView {
                    run_id: run.run_id.clone(),
                    nomination_id: None,
                    gate_id: run.gate_id.clone(),
                    gate_digest: run.gate_digest.clone(),
                    policy_digest: None,
                    evidence: run.evidence,
                }),
                ArchiveEntry::Round(run) if run.decision.promoted => Some(ChampionView {
                    run_id: run.run_id.clone(),
                    nomination_id: Some(run.nomination.id.clone()),
                    gate_id: run.gate_id.clone(),
                    gate_digest: run.gate_digest.clone(),
                    policy_digest: Some(run.policy_digest.clone()),
                    evidence: run.challenger,
                }),
                ArchiveEntry::Round(_) | ArchiveEntry::Observation(_) => champion,
            };
        }
        Ok(champion)
    }

    pub fn champion(&self, task: &TaskKey) -> Result<Option<Champion>, GoalError> {
        Ok(self.champion_view(task)?.map(|view| Champion {
            task: task.clone(),
            run_id: view.run_id,
            nomination_id: view.nomination_id,
            gate_id: view.gate_id,
            gate_digest: view.gate_digest,
            policy_digest: view.policy_digest,
        }))
    }

    pub fn policy_pin(&self, task: &TaskKey) -> Result<Option<String>, GoalError> {
        task.validate()?;
        Ok(policy_pin_from_entries(&self.entries()?, task))
    }

    pub fn context(&self, _task: &TaskKey) -> Result<RoundContext, GoalError> {
        let mut context = RoundContext::default();
        for entry in self.entries()? {
            match &entry {
                ArchiveEntry::Seed(run) => record_holdout(&mut context, &run.evidence),
                ArchiveEntry::Round(run) => {
                    context
                        .training_exposure
                        .extend(run.nomination.training_case_digests.iter().cloned());
                    record_holdout(&mut context, &run.incumbent);
                    record_holdout(&mut context, &run.challenger);
                }
                ArchiveEntry::Observation(_) => continue,
            }
            context
                .known_runs
                .insert(entry.run_id().to_string(), entry.task().clone());
        }
        Ok(context)
    }

    pub(crate) fn append_seed(
        &mut self,
        evidence: Evidence,
        assessment: Assessment,
    ) -> Result<SeedRun, GoalError> {
        let entries = self.entries()?;
        ensure!(
            !entries
                .iter()
                .any(|entry| matches!(entry, ArchiveEntry::Seed(run) if run.task == evidence.task)),
            format!("task {} already has a seed", evidence.task.slug())
        );
        validate_evidence_assessment(&evidence, &assessment)?;
        ensure!(
            assessment.eligible_for_review(),
            "seed assessment is not eligible for review"
        );
        ensure!(
            evidence.nomination_id.is_none(),
            "seed evidence must not be bound to a nomination"
        );
        validate_token("seed run id", &evidence.run_id)?;
        ensure!(
            !entries
                .iter()
                .any(|entry| entry.run_id() == evidence.run_id),
            format!("run {} already exists", evidence.run_id)
        );
        let run = SeedRun {
            schema: ARCHIVE_SCHEMA.into(),
            sequence: entries.len() as u64 + 1,
            run_id: evidence.run_id.clone(),
            task: evidence.task.clone(),
            gate_id: assessment.gate.clone(),
            gate_digest: assessment.gate_digest.clone(),
            evidence,
            assessment,
        };
        self.publish(&ArchiveEntry::Seed(Box::new(run.clone())))?;
        Ok(run)
    }

    pub(crate) fn append_round(&mut self, draft: RoundDraft) -> Result<RoundRun, GoalError> {
        let entries = self.entries()?;
        ensure!(
            entries
                .iter()
                .any(|entry| matches!(entry, ArchiveEntry::Seed(run) if run.task == draft.task)),
            "archive round requires a seed for its task"
        );
        if let Some(pin) = policy_pin_from_entries(&entries, &draft.task) {
            ensure!(
                pin == draft.policy_digest,
                "round policy identity drifted from the first comparable evaluation"
            );
        }
        ensure!(
            draft.decision.promoted == draft.comparison.promotable(),
            "round decision does not match comparison"
        );
        ensure!(
            !draft.decision.reasons.is_empty(),
            "round decision has no reasons"
        );
        ensure!(
            !draft.decision.promoted
                || (draft.incumbent_assessment.eligible_for_review()
                    && draft.challenger_assessment.eligible_for_review()),
            "promoted round assessments are not eligible for review"
        );
        ensure!(
            !draft.gate_id.trim().is_empty()
                && !draft.gate_digest.trim().is_empty()
                && !draft.policy_digest.trim().is_empty(),
            "round comparison identity is incomplete"
        );
        validate_evidence_assessment(&draft.incumbent, &draft.incumbent_assessment)?;
        validate_evidence_assessment(&draft.challenger, &draft.challenger_assessment)?;
        let sequence = entries.len() as u64 + 1;
        let run_id = format!("round-{sequence:06}");
        ensure!(
            !entries.iter().any(|entry| entry.run_id() == run_id),
            format!("run {run_id} already exists")
        );
        let run = RoundRun {
            schema: ARCHIVE_SCHEMA.into(),
            sequence,
            run_id,
            task: draft.task,
            gate_id: draft.gate_id,
            gate_digest: draft.gate_digest,
            policy_digest: draft.policy_digest,
            nomination: draft.nomination,
            incumbent: draft.incumbent,
            challenger: draft.challenger,
            incumbent_assessment: draft.incumbent_assessment,
            challenger_assessment: draft.challenger_assessment,
            comparison: draft.comparison,
            decision: draft.decision,
        };
        self.publish(&ArchiveEntry::Round(Box::new(run.clone())))?;
        Ok(run)
    }

    fn publish(&self, entry: &ArchiveEntry) -> Result<(), GoalError> {
        validate_token("run id", entry.run_id())?;
        let name = format!("{:06}-{}.json", entry.sequence(), entry.run_id());
        let bytes = serde_json::to_vec_pretty(entry)?;
        let runs = self.runs_path();
        check_append_budget(&runs, bytes.len() as u64)?;
        let final_path = runs.join(&name);
        let temp = runs.join(format!(".tmp-{}-{}", std::process::id(), entry.sequence()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(&temp);
            return Err(error.into());
        }
        drop(file);
        match fs::hard_link(&temp, &final_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&temp);
                return Err(invalid(format!("archive entry {name} already exists")));
            }
            Err(error) => {
                let _ = fs::remove_file(&temp);
                return Err(error.into());
            }
        }
        let _ = fs::remove_file(&temp);
        sync_dir(&runs).map_err(|error| {
            invalid(format!(
                "published {name} but runs directory sync failed: {error}; inspect before retrying"
            ))
        })
    }
}

fn record_holdout(context: &mut RoundContext, evidence: &Evidence) {
    context
        .used_holdout_snapshots
        .insert(evidence.holdout.snapshot_digest.clone());
    context
        .used_holdout_cases
        .extend(evidence.holdout.case_digests.iter().cloned());
}
