use std::fs;
use std::process::Command;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::discovery::{DesignNote, Disposition, Revisit};
use qoredb_goals::{ArchitectureChange, Archive, TaskKey, retrieval_memory};
use serde_json::Value;

const PLAN: &[u8] = b"same coverage, compare actual dependencies";
const FIRST: &[u8] = b"control=1 candidate=1";
const SECOND: &[u8] = b"control=2 candidate=1";

fn note(evidence: &[u8]) -> DesignNote {
    DesignNote {
        schema: "qoredb-goals/design/v1".into(),
        task: TaskKey::new("domain", "coordination"),
        prior_art: vec!["batched incremental maintenance".into()],
        hypothesis: "one interval saves a barrier".into(),
        change: ArchitectureChange {
            plan_sha256: sha256_hex(PLAN),
            strongest_control: "parallel delta requests".into(),
            binding_constraint: "dependent exchanges".into(),
            mechanism: "one joint interval".into(),
            displaced_work: "proof construction".into(),
            distinguishing_case: "ownership change".into(),
            stop_if: "no barrier saved".into(),
        },
        evidence_sha256: sha256_hex(evidence),
        disposition: Disposition::Equivalent,
        finding: "the requests were already independent".into(),
        reopen_if: "a necessary dependency changes".into(),
        revisit: None,
    }
}

#[test]
fn repeated_records_are_idempotent_and_not_promotion_or_learning_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut archive = Archive::init(dir.path()).unwrap();
    let first = archive.record_design(note(FIRST), PLAN, FIRST).unwrap();
    let again = archive.record_design(note(FIRST), PLAN, FIRST).unwrap();
    assert_eq!(again.run_id, first.run_id);
    let task = first.note.task;
    drop(archive);
    let archive = Archive::open(dir.path()).unwrap();
    assert_eq!(archive.designs().unwrap().len(), 1);
    assert!(archive.champion(&task).unwrap().is_none());
    let context = archive.context(&task).unwrap();
    assert!(context.known_runs.is_empty() && context.used_holdout_cases.is_empty());
    assert!(retrieval_memory(&archive, &task, 10).unwrap().is_empty());
}

#[test]
fn a_generic_observation_cannot_bypass_revision_checks() {
    let dir = tempfile::tempdir().unwrap();
    let mut archive = Archive::init(dir.path()).unwrap();
    archive.record_design(note(FIRST), PLAN, FIRST).unwrap();
    let mut entries = archive.entries().unwrap();
    let Some(qoredb_goals::ArchiveEntry::Observation(run)) = entries.pop() else {
        panic!("missing design");
    };
    let mut forged = run.observation;
    forged.details["note"]["finding"] = "relabelled".into();
    assert!(archive.record_observation(forged).is_err());
    assert_eq!(archive.designs().unwrap().len(), 1);
}

#[test]
fn revisit_requires_latest_in_scope_a_changed_assumption_and_unseen_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let mut archive = Archive::init(dir.path()).unwrap();
    let first = archive.record_design(note(FIRST), PLAN, FIRST).unwrap();
    let mut other = note(FIRST);
    other.task.failure_family = "different".into();
    let unrelated = archive.record_design(other, PLAN, FIRST).unwrap();
    let mut revision = note(SECOND);
    assert!(
        archive
            .record_design(revision.clone(), PLAN, SECOND)
            .is_err()
    );
    revision.revisit = Some(Revisit {
        previous_run: unrelated.run_id,
        changed_assumption: "different ownership topology".into(),
    });
    assert!(
        archive
            .record_design(revision.clone(), PLAN, SECOND)
            .is_err()
    );
    revision.revisit.as_mut().unwrap().previous_run = first.run_id.clone();
    let mut blank = revision.clone();
    blank.revisit.as_mut().unwrap().changed_assumption = "  ".into();
    assert!(archive.record_design(blank, PLAN, SECOND).is_err());
    revision.finding = "candidate removes a necessary exchange".into();
    revision.disposition = Disposition::Refine;
    let second = archive
        .record_design(revision.clone(), PLAN, SECOND)
        .unwrap();
    let mut stale = revision.clone();
    stale.evidence_sha256 = sha256_hex(b"third");
    assert!(archive.record_design(stale, PLAN, b"third").is_err());
    revision.revisit.as_mut().unwrap().previous_run = second.run_id;
    revision.evidence_sha256 = sha256_hex(FIRST);
    assert!(archive.record_design(revision, PLAN, FIRST).is_err());
    assert_eq!(
        archive
            .record_design(note(FIRST), PLAN, FIRST)
            .unwrap()
            .sequence,
        1
    );
    assert_eq!(archive.designs().unwrap().len(), 3);
}

#[test]
fn incomplete_or_promoting_decisions_and_mismatched_artifacts_are_refused() {
    assert!(note(FIRST).check_inputs(b"different", FIRST).is_err());
    assert!(note(FIRST).check_inputs(PLAN, SECOND).is_err());
    assert!(note(b" ").check_inputs(PLAN, b" ").is_err());
    assert!(note(PLAN).check_inputs(PLAN, PLAN).is_err());
    let mut value = serde_json::to_value(note(FIRST)).unwrap();
    value["promoted"] = true.into();
    assert!(serde_json::from_value::<DesignNote>(value).is_err());
    let mut partial = note(FIRST);
    partial.prior_art.clear();
    assert!(partial.check_inputs(PLAN, FIRST).is_err());
    let mut unbounded = note(FIRST);
    unbounded.reopen_if.clear();
    assert!(unbounded.check_inputs(PLAN, FIRST).is_err());
}

#[test]
fn cli_checks_file_bytes_and_exposes_the_scoped_decision() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .current_dir(base)
            .args(args)
            .args(["--archive", "archive", "--json"])
            .output()
            .unwrap()
    };
    let record = [
        "record-design",
        "--decision",
        "note",
        "--plan",
        "plan",
        "--evidence",
        "data",
    ];
    fs::write(base.join("note"), serde_json::to_vec(&note(FIRST)).unwrap()).unwrap();
    fs::write(base.join("plan"), PLAN).unwrap();
    fs::write(base.join("data"), SECOND).unwrap();
    assert_eq!(cli(&record).status.code(), Some(1));
    assert!(!base.join("archive").exists());
    fs::write(base.join("data"), FIRST).unwrap();
    let ok = cli(&record);
    assert!(ok.status.success(), "{:?}", ok.stderr);
    let list = cli(&[
        "designs",
        "--task",
        "domain",
        "--failure-family",
        "coordination",
    ]);
    let entries: Vec<Value> = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(
        entries,
        [serde_json::from_slice::<Value>(&ok.stdout).unwrap()]
    );
    assert_eq!(entries[0]["note"]["disposition"], "equivalent");
    let empty = cli(&["designs", "--failure-family", "other"]);
    assert_eq!(
        serde_json::from_slice::<Vec<Value>>(&empty.stdout).unwrap(),
        Vec::<Value>::new()
    );
    let rows: Value = serde_json::from_slice(&cli(&["history"]).stdout).unwrap();
    assert_eq!(rows[0]["kind"], "observation");
    assert!(rows[0]["promoted"].is_null());
}
