mod support;

use std::fs;

use qoredb_goals::{
    Archive, CheckRule, Evidence, GoalError, Nomination, RoundRun, TaskKey, qoredb_gate,
    qoredb_policy, run_round, seed,
};
use tempfile::TempDir;

fn init() -> (TempDir, Archive) {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = Archive::init(dir.path()).expect("archive");
    (dir, archive)
}

fn seeded() -> (TempDir, Archive) {
    let (dir, mut archive) = init();
    seed(
        &mut archive,
        &qoredb_gate(),
        support::evidence("seed-run", None, "seed-holdout", &["seed-case"], 0.70),
    )
    .expect("seed");
    (dir, archive)
}

fn evidence_for(
    task: &TaskKey,
    run_id: &str,
    nomination_id: Option<&str>,
    snapshot: &str,
    cases: &[&str],
    score: f64,
) -> Evidence {
    let mut evidence = support::evidence(run_id, nomination_id, snapshot, cases, score);
    evidence.task = task.clone();
    support::bind_reports(&mut evidence);
    evidence
}

fn nomination_for(
    task: &TaskKey,
    id: &str,
    training: &[&str],
    holdout: &[&str],
    memory: &[&str],
) -> Nomination {
    let mut nomination = support::nomination_for(id, training, holdout, memory);
    nomination.task = task.clone();
    nomination
}

fn seed_task(archive: &mut Archive, task: &TaskKey, run_id: &str, snapshot: &str, cases: &[&str]) {
    seed(
        archive,
        &qoredb_gate(),
        evidence_for(task, run_id, None, snapshot, cases, 0.70),
    )
    .expect("seed task");
}

fn archive_round(
    archive: &mut Archive,
    nomination: Nomination,
    incumbent: Evidence,
    challenger: Evidence,
) -> RoundRun {
    run_round(
        archive,
        &qoredb_gate(),
        &qoredb_policy(),
        nomination,
        incumbent,
        challenger,
    )
    .expect("round")
}

#[test]
fn ambiguous_task_slugs_keep_separate_champions() {
    let (_dir, mut archive) = init();
    let first = TaskKey::new("a", "b__c");
    let second = TaskKey::new("a__b", "c");
    assert_eq!(first.slug(), second.slug());
    seed_task(&mut archive, &first, "seed-a", "snap-a", &["case-a"]);
    seed_task(&mut archive, &second, "seed-b", "snap-b", &["case-b"]);

    assert_eq!(
        archive.champion_view(&first).unwrap().unwrap().run_id,
        "seed-a"
    );
    assert_eq!(
        archive.champion_view(&second).unwrap().unwrap().run_id,
        "seed-b"
    );
    assert_eq!(archive.entries().unwrap().len(), 2);
}

#[test]
fn one_writer_lock_blocks_a_second_archive_handle() {
    let (dir, archive) = init();
    let error = Archive::open(dir.path()).expect_err("second writer must fail");
    assert!(error.to_string().contains("locked"), "{error}");
    drop(archive);
    let reopened = Archive::open(dir.path()).expect("lock released on drop");
    assert!(reopened.entries().unwrap().is_empty());
}

#[test]
fn missing_or_invalid_archive_is_refused_without_reset() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing-archive");
    let error = Archive::open(&missing).expect_err("missing archive");
    assert!(matches!(error, GoalError::NotFound(_)));
    assert!(!missing.exists());

    let empty = tempfile::tempdir().expect("tempdir");
    Archive::open(empty.path()).expect_err("uninitialized archive");
    assert!(!empty.path().join("runs").exists());

    let dirty = tempfile::tempdir().expect("tempdir");
    let keep = dirty.path().join("keep");
    fs::write(&keep, b"not an archive").unwrap();
    Archive::init(dirty.path()).expect_err("init must not reset a non-empty directory");
    assert!(keep.exists());
    assert!(!dirty.path().join("runs").exists());

    let (seeded_dir, archive) = seeded();
    let seed_path = seeded_dir.path().join("runs/000001-seed-run.json");
    drop(archive);
    fs::remove_file(seeded_dir.path().join("archive.marker")).unwrap();
    Archive::open(seeded_dir.path()).expect_err("marker missing");
    assert!(seed_path.exists(), "failed open must not reset the log");
}

#[test]
fn duplicate_and_malformed_log_entries_are_refused_without_reset() {
    let (dir, archive) = seeded();
    drop(archive);
    let runs = dir.path().join("runs");
    let original = fs::read(runs.join("000001-seed-run.json")).unwrap();

    let mut duplicate: serde_json::Value = serde_json::from_slice(&original).unwrap();
    duplicate["run_id"] = "duplicate".into();
    fs::write(
        runs.join("000001-duplicate.json"),
        serde_json::to_vec(&duplicate).unwrap(),
    )
    .unwrap();
    let error = Archive::open(dir.path()).expect_err("duplicate sequence");
    assert!(error.to_string().contains("sequence"), "{error}");
    fs::remove_file(runs.join("000001-duplicate.json")).unwrap();

    let mut value: serde_json::Value = serde_json::from_slice(&original).unwrap();
    value["sequence"] = 2.into();
    fs::write(
        runs.join("000002-seed-run.json"),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
    let error = Archive::open(dir.path()).expect_err("duplicate run id");
    assert!(
        error.to_string().contains("duplicate durable run id"),
        "{error}"
    );
    fs::remove_file(runs.join("000002-seed-run.json")).unwrap();

    let reopened = Archive::open(dir.path()).expect("clean log reopens");
    assert_eq!(reopened.entries().unwrap().len(), 1);
}

#[test]
fn symlinked_log_entries_are_refused() {
    let (dir, archive) = seeded();
    drop(archive);
    let runs = dir.path().join("runs");
    std::os::unix::fs::symlink(
        runs.join("000001-seed-run.json"),
        runs.join("000002-linked.json"),
    )
    .unwrap();
    let error = Archive::open(dir.path()).expect_err("symlink entry");
    assert!(error.to_string().contains("symlink"), "{error}");
}

#[test]
fn rejected_and_obsolete_rounds_never_become_champion() {
    let (_dir, mut archive) = seeded();
    let task = support::task();
    let rejected = archive_round(
        &mut archive,
        nomination_for(&task, "n-rejected", &["train-1"], &["case-1"], &[]),
        evidence_for(&task, "inc-1", None, "holdout-1", &["case-1"], 0.80),
        evidence_for(
            &task,
            "chg-1",
            Some("n-rejected"),
            "holdout-1",
            &["case-1"],
            0.80,
        ),
    );
    assert!(!rejected.decision.promoted);
    assert_eq!(
        archive.champion_view(&task).unwrap().unwrap().run_id,
        "seed-run"
    );

    let promoted = archive_round(
        &mut archive,
        nomination_for(&task, "n-promoted", &["train-2"], &["case-2"], &[]),
        evidence_for(&task, "inc-2", None, "holdout-2", &["case-2"], 0.80),
        evidence_for(
            &task,
            "chg-2",
            Some("n-promoted"),
            "holdout-2",
            &["case-2"],
            0.90,
        ),
    );
    assert!(promoted.decision.promoted);
    let champion = archive.champion_view(&task).unwrap().unwrap();
    assert_eq!(champion.run_id, promoted.run_id);
    assert_eq!(champion.nomination_id.as_deref(), Some("n-promoted"));

    let kept = archive_round(
        &mut archive,
        nomination_for(&task, "n-obsolete", &["train-3"], &["case-3"], &[]),
        evidence_for(
            &task,
            "inc-3",
            Some("n-promoted"),
            "holdout-3",
            &["case-3"],
            0.90,
        ),
        evidence_for(
            &task,
            "chg-3",
            Some("n-obsolete"),
            "holdout-3",
            &["case-3"],
            0.90,
        ),
    );
    assert!(!kept.decision.promoted);
    assert_eq!(
        archive.champion_view(&task).unwrap().unwrap().run_id,
        promoted.run_id
    );
}

#[test]
fn rejected_domain_invalid_evidence_stays_auditable_without_bricking_the_log() {
    let (_dir, mut archive) = seeded();
    let task = support::task();
    let mut challenger = evidence_for(
        &task,
        "chg-zero",
        Some("n-zero"),
        "holdout-zero",
        &["case-zero"],
        0.90,
    );
    challenger.dataset.logical_retained_bytes = 0;
    let run = archive_round(
        &mut archive,
        nomination_for(&task, "n-zero", &["train-zero"], &["case-zero"], &[]),
        evidence_for(
            &task,
            "inc-zero",
            None,
            "holdout-zero",
            &["case-zero"],
            0.80,
        ),
        challenger,
    );
    assert!(!run.decision.promoted);
    assert_eq!(archive.entries().unwrap().len(), 2);
}

#[test]
fn first_comparable_kept_round_pins_policy_for_later_rounds() {
    let (_dir, mut archive) = seeded();
    let task = support::task();
    let kept = archive_round(
        &mut archive,
        nomination_for(&task, "n-kept", &["train-1"], &["case-1"], &[]),
        evidence_for(&task, "inc-1", None, "holdout-1", &["case-1"], 0.80),
        evidence_for(
            &task,
            "chg-1",
            Some("n-kept"),
            "holdout-1",
            &["case-1"],
            0.80,
        ),
    );
    assert!(!kept.decision.promoted);
    assert!(archive.policy_pin(&task).unwrap().is_some());

    let nomination = nomination_for(&task, "n-next", &["train-2"], &["case-2"], &[]);
    let incumbent = evidence_for(&task, "inc-2", None, "holdout-2", &["case-2"], 0.80);
    let challenger = evidence_for(
        &task,
        "chg-2",
        Some("n-next"),
        "holdout-2",
        &["case-2"],
        0.95,
    );
    let mut other_policy = qoredb_policy();
    other_policy.min_holdout_gain = 0.50;
    let error = run_round(
        &mut archive,
        &qoredb_gate(),
        &other_policy,
        nomination,
        incumbent,
        challenger,
    )
    .expect_err("a new policy after a comparable kept round must be refused");
    assert!(
        error.to_string().contains("policy identity drifted"),
        "{error}"
    );
    assert_eq!(archive.entries().unwrap().len(), 2);
}

#[test]
fn gate_policy_and_profile_drift_are_refused_before_admission() {
    let (_dir, mut archive) = seeded();
    let task = support::task();
    let nomination = nomination_for(&task, "n-1", &["train-1"], &["case-1"], &[]);
    let incumbent = evidence_for(&task, "inc-1", None, "holdout-1", &["case-1"], 0.80);
    let challenger = evidence_for(&task, "chg-1", Some("n-1"), "holdout-1", &["case-1"], 0.90);
    let mut other_gate = qoredb_gate();
    let same_id = other_gate.id();
    other_gate.checks[0].rule = CheckRule::MetricPresent {
        names: vec!["changed_rule".into()],
    };
    assert_eq!(other_gate.id(), same_id);
    let error = run_round(
        &mut archive,
        &other_gate,
        &qoredb_policy(),
        nomination,
        incumbent,
        challenger,
    )
    .expect_err("gate drift");
    assert!(error.to_string().contains("gate identity drift"), "{error}");

    let nomination = nomination_for(&task, "n-2", &["train-2"], &["case-2"], &[]);
    let mut incumbent = evidence_for(&task, "inc-2", None, "holdout-2", &["case-2"], 0.80);
    let mut challenger = evidence_for(&task, "chg-2", Some("n-2"), "holdout-2", &["case-2"], 0.90);
    incumbent.environment.profile = "drifted-profile".into();
    challenger.environment.profile = "drifted-profile".into();
    let error = run_round(
        &mut archive,
        &qoredb_gate(),
        &qoredb_policy(),
        nomination,
        incumbent,
        challenger,
    )
    .expect_err("profile drift");
    assert!(error.to_string().contains("profile drift"), "{error}");
    assert_eq!(archive.entries().unwrap().len(), 1);

    let promoted = archive_round(
        &mut archive,
        nomination_for(&task, "n-3", &["train-3"], &["case-3"], &[]),
        evidence_for(&task, "inc-3", None, "holdout-3", &["case-3"], 0.80),
        evidence_for(&task, "chg-3", Some("n-3"), "holdout-3", &["case-3"], 0.90),
    );
    assert!(promoted.decision.promoted);

    let nomination = nomination_for(&task, "n-4", &["train-4"], &["case-4"], &[]);
    let incumbent = evidence_for(&task, "inc-4", Some("n-3"), "holdout-4", &["case-4"], 0.90);
    let challenger = evidence_for(&task, "chg-4", Some("n-4"), "holdout-4", &["case-4"], 0.95);
    let mut other_policy = qoredb_policy();
    other_policy.min_holdout_gain = 0.50;
    let error = run_round(
        &mut archive,
        &qoredb_gate(),
        &other_policy,
        nomination,
        incumbent,
        challenger,
    )
    .expect_err("policy drift");
    assert!(
        error.to_string().contains("policy identity drifted"),
        "{error}"
    );
    assert_eq!(archive.entries().unwrap().len(), 2);
}

#[test]
fn exposure_is_global_by_content_but_memory_is_domain_scoped() {
    let (_dir, mut archive) = init();
    let first = TaskKey::new("task-a", "family");
    let second = TaskKey::new("task-b", "family");
    seed_task(
        &mut archive,
        &first,
        "seed-a",
        "shared-snapshot",
        &["shared-case"],
    );
    seed_task(&mut archive, &second, "seed-b", "snapshot-b", &["case-b"]);

    let nomination = nomination_for(&second, "n-b", &["train-b"], &["shared-case"], &["seed-a"]);
    let incumbent = evidence_for(
        &second,
        "inc-b",
        None,
        "shared-snapshot",
        &["shared-case"],
        0.80,
    );
    let challenger = evidence_for(
        &second,
        "chg-b",
        Some("n-b"),
        "shared-snapshot",
        &["shared-case"],
        0.90,
    );
    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    let codes: Vec<&str> = run
        .comparison
        .violations
        .iter()
        .map(|violation| violation.code.as_str())
        .collect();
    for expected in [
        "holdout_not_fresh",
        "holdout_cases_not_fresh",
        "memory_task_mismatch",
    ] {
        assert!(codes.contains(&expected), "missing {expected} in {codes:?}");
    }
    let context = archive.context(&first).unwrap();
    assert!(context.used_holdout_cases.contains("case-b"));
    assert!(context.used_holdout_snapshots.contains("snapshot-b"));
}

#[test]
fn aggregate_archive_read_budget_is_checked_before_parsing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("archive");
    drop(Archive::init(&root).unwrap());
    for index in 1..=5 {
        let name = format!("{index:06}-sparse-{index}.json");
        std::fs::File::create(root.join("runs").join(name))
            .unwrap()
            .set_len(14 * 1024 * 1024)
            .unwrap();
    }
    let error = Archive::open(&root).unwrap_err();
    assert!(error.to_string().contains("total read budget"), "{error}");
}
