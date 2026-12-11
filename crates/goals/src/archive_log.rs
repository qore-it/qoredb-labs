//! Private log primitives for `archive`: bounded read validation, single-writer
//! locking and directory durability. Kept out of the public API.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::GoalError;
use crate::canonical::digest_of;
use crate::evidence::Evidence;
use crate::gate::Assessment;
use crate::model::TaskKey;

pub(super) const LOCK_FILE: &str = ".lock";
const MAX_ENTRIES: usize = 4_096;
const MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 64 * 1024 * 1024;

macro_rules! check {
    ($condition:expr, $message:expr) => {
        if !$condition {
            return Err(invalid($message));
        }
    };
}

pub(super) struct ParsedEntry {
    pub(super) sequence: u64,
    pub(super) entry: super::ArchiveEntry,
}

struct EntryFile {
    sequence: u64,
    name: String,
    run_id: String,
    path: PathBuf,
    bytes: u64,
}

fn entry_files(path: &Path) -> Result<(Vec<EntryFile>, u64), GoalError> {
    let mut files = Vec::new();
    let mut total = 0;
    for (index, item) in fs::read_dir(path)?.enumerate() {
        check!(
            index < MAX_ENTRIES * 2,
            "archive runs directory exceeds scan bound"
        );
        let item = item?;
        let kind = item.file_type()?;
        check!(!kind.is_symlink(), "symlink in archive runs");
        check!(kind.is_file(), "archive runs requires regular files");
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| invalid("archive run filename is not valid UTF-8"))?;
        if name.starts_with(".tmp-") {
            continue;
        }
        let bytes = item.metadata()?.len();
        check!(
            bytes <= MAX_ENTRY_BYTES,
            format!("archive entry {name} exceeds size bound")
        );
        total += bytes;
        check!(
            files.len() < MAX_ENTRIES && total <= MAX_ARCHIVE_BYTES,
            "archive exceeds total read budget"
        );
        let (sequence, run_id) = parse_entry_name(&name)?;
        files.push(EntryFile {
            sequence,
            name,
            run_id,
            path: item.path(),
            bytes,
        });
    }
    Ok((files, total))
}

pub(super) fn read_entries(path: &Path) -> Result<Vec<super::ArchiveEntry>, GoalError> {
    let (files, _) = entry_files(path)?;
    let mut parsed = Vec::with_capacity(files.len());
    for file in files {
        let mut bytes = Vec::new();
        File::open(file.path)?
            .take(file.bytes + 1)
            .read_to_end(&mut bytes)?;
        check!(
            bytes.len() as u64 == file.bytes,
            format!("archive entry {} changed during read", file.name)
        );
        let entry: super::ArchiveEntry = serde_json::from_slice(&bytes)
            .map_err(|error| invalid(format!("archive entry {}: {error}", file.name)))?;
        check!(
            entry.schema() == super::ARCHIVE_SCHEMA
                && entry.sequence() == file.sequence
                && entry.run_id() == file.run_id,
            format!(
                "archive entry {} does not match its filename or schema",
                file.name
            )
        );
        parsed.push(ParsedEntry {
            sequence: file.sequence,
            entry,
        });
    }
    parsed.sort_by_key(|item| item.sequence);
    validate_entries(&parsed)?;
    Ok(parsed.into_iter().map(|item| item.entry).collect())
}

pub(super) fn check_append_budget(path: &Path, bytes: u64) -> Result<(), GoalError> {
    let (files, total) = entry_files(path)?;
    check!(
        bytes <= MAX_ENTRY_BYTES,
        "new archive entry exceeds size bound"
    );
    check!(
        files.len() < MAX_ENTRIES && total + bytes <= MAX_ARCHIVE_BYTES,
        "new entry would exceed archive budget"
    );
    Ok(())
}

pub(super) fn parse_entry_name(name: &str) -> Result<(u64, String), GoalError> {
    let stem = name
        .strip_suffix(".json")
        .ok_or_else(|| invalid(format!("archive entry {name} is not JSON")))?;
    let (prefix, run_id) = stem
        .split_once('-')
        .ok_or_else(|| invalid(format!("archive entry {name} lacks a sequence")))?;
    check!(
        !prefix.is_empty() && prefix.bytes().all(|byte| byte.is_ascii_digit()),
        format!("archive entry {name} has a malformed sequence")
    );
    let sequence: u64 = prefix
        .parse()
        .map_err(|_| invalid(format!("archive entry {name} sequence overflows")))?;
    check!(
        format!("{sequence:06}-{run_id}.json") == name,
        format!("archive entry {name} has a bad sequence prefix")
    );
    crate::model::validate_token("run id", run_id)?;
    Ok((sequence, run_id.to_string()))
}

pub(super) fn policy_pin_from_entries(
    entries: &[super::ArchiveEntry],
    task: &TaskKey,
) -> Option<String> {
    entries.iter().find_map(|entry| match entry {
        super::ArchiveEntry::Round(run) if entry.task() == task && comparable_round(run) => {
            Some(run.policy_digest.clone())
        }
        _ => None,
    })
}

fn comparable_round(run: &super::RoundRun) -> bool {
    run.incumbent_assessment.eligible_for_review()
        && run.challenger_assessment.eligible_for_review()
        && run.comparison.violations.iter().all(|violation| {
            matches!(
                violation.code.as_str(),
                "holdout_not_improved" | "cost_per_outcome_worse"
            )
        })
}

pub(super) fn validate_entries(parsed: &[ParsedEntry]) -> Result<(), GoalError> {
    let mut run_ids = BTreeSet::new();
    let mut seeded = BTreeSet::new();
    let mut gates: BTreeMap<TaskKey, (String, String)> = BTreeMap::new();
    let mut policies: BTreeMap<TaskKey, String> = BTreeMap::new();
    for (index, item) in parsed.iter().enumerate() {
        check!(
            item.sequence == index as u64 + 1,
            format!(
                "archive sequence gap: expected {}, found {}",
                index + 1,
                item.sequence
            )
        );
        check!(
            run_ids.insert(item.entry.run_id().to_string()),
            format!("duplicate durable run id {}", item.entry.run_id())
        );
        let task = item.entry.task();
        task.validate()?;
        match &item.entry {
            super::ArchiveEntry::Seed(run) => {
                check!(
                    seeded.insert(task.clone()),
                    format!("duplicate seed for {}", task.slug())
                );
                check!(
                    run.evidence.task == *task && run.evidence.run_id == run.run_id,
                    "seed evidence is not bound to its run"
                );
                check!(
                    run.evidence.nomination_id.is_none(),
                    "seed evidence carries a nomination"
                );
                validate_evidence_assessment(&run.evidence, &run.assessment)?;
                check!(
                    run.assessment.eligible_for_review(),
                    "seed assessment is not eligible for review"
                );
                check!(
                    !run.gate_id.is_empty()
                        && !run.gate_digest.is_empty()
                        && run.gate_id == run.assessment.gate
                        && run.gate_digest == run.assessment.gate_digest,
                    "seed gate identity is inconsistent"
                );
                gates.insert(task.clone(), (run.gate_id.clone(), run.gate_digest.clone()));
            }
            super::ArchiveEntry::Round(run) => {
                check!(
                    seeded.contains(task),
                    format!("round for {} appears before its seed", task.slug())
                );
                check!(
                    !run.gate_id.is_empty()
                        && !run.gate_digest.is_empty()
                        && gates.get(task).is_some_and(|(gate, digest)| {
                            gate == &run.gate_id && digest == &run.gate_digest
                        })
                        && run.incumbent_assessment.gate_digest == run.gate_digest
                        && run.challenger_assessment.gate_digest == run.gate_digest,
                    "round gate identity drifted from its seed"
                );
                check!(
                    !run.policy_digest.is_empty(),
                    "round policy identity is empty"
                );
                if let Some(pin) = policies.get(task) {
                    check!(
                        pin == &run.policy_digest,
                        "round policy identity drifted from the first comparable evaluation"
                    );
                }
                if comparable_round(run) {
                    policies
                        .entry(task.clone())
                        .or_insert(run.policy_digest.clone());
                }
                check!(
                    run.nomination.task == *task
                        && run.incumbent.task == *task
                        && run.challenger.task == *task,
                    "round observations do not share its task"
                );
                check!(
                    run.challenger.nomination_id.as_deref() == Some(run.nomination.id.as_str()),
                    "challenger evidence is not bound to its nomination"
                );
                validate_evidence_assessment(&run.incumbent, &run.incumbent_assessment)?;
                validate_evidence_assessment(&run.challenger, &run.challenger_assessment)?;
                check!(
                    run.decision.promoted == run.comparison.promotable(),
                    "round decision does not match comparison"
                );
                check!(
                    !run.decision.reasons.is_empty(),
                    "round decision has no reasons"
                );
                check!(
                    !run.decision.promoted
                        || (run.incumbent_assessment.eligible_for_review()
                            && run.challenger_assessment.eligible_for_review()),
                    "promoted round assessments are not eligible for review"
                );
                run.nomination.validate()?;
            }
            super::ArchiveEntry::Observation(run) => run.validate()?,
        }
    }
    Ok(())
}

pub(super) fn validate_evidence_assessment(
    evidence: &Evidence,
    assessment: &Assessment,
) -> Result<(), GoalError> {
    check!(
        assessment.evidence_run == evidence.run_id
            && !assessment.gate.is_empty()
            && !assessment.gate_digest.is_empty()
            && assessment.evidence_digest == digest_of(evidence)?,
        "assessment does not match evidence bytes"
    );
    Ok(())
}

pub(super) fn prepare_root(root: &Path) -> Result<(), GoalError> {
    match fs::symlink_metadata(root) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(invalid("archive root may not be a symlink"))
        }
        Ok(meta) if !meta.is_dir() => Err(invalid("archive root is not a directory")),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(root)?;
            ensure_existing_dir(root)
        }
        Err(error) => Err(error.into()),
    }
}

pub(super) fn ensure_existing_dir(path: &Path) -> Result<(), GoalError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            Err(invalid("archive root may not be a symlink"))
        }
        Ok(meta) if !meta.is_dir() => Err(invalid("archive root is not a directory")),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(GoalError::NotFound(
            format!("archive {} does not exist; initialize it", path.display()),
        )),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn acquire_lock(root: &Path) -> Result<File, GoalError> {
    let path = root.join(LOCK_FILE);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(invalid("archive lock may not be a symlink"));
        }
        Ok(meta) if !meta.is_file() => {
            return Err(invalid("archive lock is not a regular file"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(invalid("archive is locked by another writer")),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(super) fn sync_dir(path: &Path) -> Result<(), GoalError> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub(super) fn invalid(message: impl Into<String>) -> GoalError {
    GoalError::Invalid(message.into())
}
