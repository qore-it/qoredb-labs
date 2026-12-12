mod support;

use qoredb_goals::{
    Archive, Direction, Evidence, PromotionPolicy, RoundRun, SourceKind, evaluate, qoredb_gate,
    qoredb_policy, run_round, seed,
};
use tempfile::TempDir;

fn seeded_archive() -> (TempDir, Archive) {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut archive = Archive::init(dir.path()).expect("archive");
    let evidence = support::evidence("seed-run", None, "seed-holdout", &["seed-case"], 0.70);
    let run = seed(&mut archive, &qoredb_gate(), evidence).expect("seed");
    assert!(run.assessment.eligible_for_review());
    (dir, archive)
}

fn common_evidence(
    run_id: &str,
    nomination_id: Option<&str>,
    snapshot: &str,
    cases: &[&str],
    score: f64,
) -> Evidence {
    support::evidence(run_id, nomination_id, snapshot, cases, score)
}

fn archive_round(
    archive: &mut Archive,
    nomination: qoredb_goals::Nomination,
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
fn qoredb_policy_matches_floor() {
    let policy = qoredb_policy();
    assert_eq!(policy.minimum_evidence_bytes, 2_000_000_000_000_000);
    assert!(policy.require_non_screen);
    assert_eq!(policy.max_cost_increase_permille, 0);
    policy.validate().expect("policy");
    let _ = PromotionPolicy::validate(&policy);
}

#[test]
fn better_score_cannot_buy_a_weaker_plan_a_smaller_suite_or_one_failed_goal() {
    for change in ["plan", "denominator", "G09"] {
        let (_dir, mut archive) = seeded_archive();
        let nomination = support::nomination_for("n", &[], &["case"], &[]);
        let incumbent = common_evidence("inc", None, "snap", &["case"], 0.5);
        let mut challenger = common_evidence("chg", Some("n"), "snap", &["case"], 1.0);
        let verification = challenger.verification.as_mut().unwrap();
        let suite = verification
            .reports
            .iter_mut()
            .find(|r| r.name == "G09")
            .unwrap();
        match change {
            "plan" => verification.plan_sha256 = "a".repeat(64),
            "denominator" => {
                suite.planned = 1;
                suite.checked = 1;
            }
            _ => suite.failed = 1,
        }
        support::bind_reports(&mut challenger);
        let run = archive_round(&mut archive, nomination, incumbent, challenger);
        assert!(!run.decision.promoted);
        let expected = if change == "G09" {
            "challenger_gate_not_accepted"
        } else {
            "scope_mismatch"
        };
        assert!(run.comparison.violations.iter().any(|v| v.code == expected));
        assert_eq!(
            archive
                .champion_view(&support::task())
                .unwrap()
                .unwrap()
                .run_id,
            "seed-run"
        );
    }
}

#[test]
fn lower_is_better_policy_is_portable() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &[]);
    let mut incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let mut challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.80);
    incumbent.metrics.get_mut("latency_p99_ms").unwrap().value = 50.0;
    challenger.metrics.get_mut("latency_p99_ms").unwrap().value = 40.0;
    let mut policy = qoredb_policy();
    policy.holdout_metric = "latency_p99_ms".into();
    policy.holdout_direction = Direction::Down;
    policy.min_holdout_gain = 5.0;

    let run = run_round(
        &mut archive,
        &qoredb_gate(),
        &policy,
        nomination,
        incumbent,
        challenger,
    )
    .expect("round");
    assert!(run.decision.promoted, "reasons: {:?}", run.decision.reasons);
    assert_eq!(run.comparison.holdout_gain, Some(10.0));
}

#[test]
fn held_out_improvement_promotes_and_archives() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for(
        "n-1",
        &["train-1"],
        &["case-1-a", "case-1-b"],
        &["seed-run"],
    );
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a", "case-1-b"], 0.80);
    let mut challenger = common_evidence(
        "chg-1",
        Some("n-1"),
        "holdout-1",
        &["case-1-a", "case-1-b"],
        0.84,
    );
    challenger.outcomes.cost_micro_usd = 900_000;

    assert!(
        evaluate(&qoredb_gate(), &challenger)
            .unwrap()
            .eligible_for_review()
    );
    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(run.decision.promoted, "reasons: {:?}", run.decision.reasons);
    assert!(run.comparison.violations.is_empty());
    assert!((run.comparison.holdout_gain.unwrap() - 0.04).abs() < 1e-9);
    assert_eq!(archive.entries().unwrap().len(), 2);
    let champion = archive
        .champion_view(&support::task())
        .unwrap()
        .expect("champion");
    assert_eq!(champion.nomination_id.as_deref(), Some("n-1"));
    assert_eq!(champion.run_id, run.run_id);
}

#[test]
fn equal_holdout_leaves_incumbent_even_with_lower_cost() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &["seed-run"]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let mut challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.80);
    challenger.outcomes.cost_micro_usd = 100_000;

    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    assert!(
        run.comparison
            .violations
            .iter()
            .any(|violation| violation.code == "holdout_not_improved")
    );
    let champion = archive.champion_view(&support::task()).unwrap().unwrap();
    assert_eq!(champion.run_id, "seed-run");
}

#[test]
fn worse_cost_per_independent_outcome_blocks_promotion() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &["seed-run"]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let mut challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.95);
    challenger.outcomes.cost_micro_usd = 2_000_000;
    challenger.outcomes.independently_accepted = 50;
    challenger.outcomes.accepted = 50;
    challenger.outcomes.attempted = 60;

    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    assert!(
        run.comparison
            .violations
            .iter()
            .any(|violation| violation.code == "cost_per_outcome_worse")
    );
    assert!(
        run.comparison.challenger_cost_per_outcome.unwrap()
            > run.comparison.incumbent_cost_per_outcome.unwrap()
    );
}

#[test]
fn mismatched_environment_dataset_and_holdout_are_rejected() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &["seed-run"]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let mut challenger = common_evidence("chg-1", Some("n-1"), "holdout-2", &["case-2-a"], 0.95);
    challenger.dataset.digest = "different-dataset".into();
    challenger.environment.profile = "different-profile".into();

    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    let codes: Vec<&str> = run
        .comparison
        .violations
        .iter()
        .map(|violation| violation.code.as_str())
        .collect();
    for expected in [
        "environment_mismatch",
        "dataset_mismatch",
        "holdout_snapshot_mismatch",
        "holdout_cases_mismatch",
        "nomination_holdout_mismatch",
    ] {
        assert!(codes.contains(&expected), "missing {expected} in {codes:?}");
    }
}

#[test]
fn training_holdout_overlap_is_rejected() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["case-1-a"], &["case-1-a"], &["seed-run"]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.95);

    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    assert!(
        run.comparison
            .violations
            .iter()
            .any(|violation| violation.code == "training_overlap")
    );
}

#[test]
fn safety_regression_blocks_even_a_strong_score() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &["seed-run"]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let mut challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.99);
    challenger
        .safety
        .iter_mut()
        .find(|check| check.name == "durability")
        .unwrap()
        .passed = false;

    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    let codes: Vec<&str> = run
        .comparison
        .violations
        .iter()
        .map(|violation| violation.code.as_str())
        .collect();
    assert!(codes.contains(&"safety_regression"), "{codes:?}");
    assert!(codes.contains(&"challenger_gate_not_accepted"), "{codes:?}");
}

#[test]
fn synthetic_screen_and_unknown_memory_are_rejected() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &["missing-run"]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let mut challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.99);
    challenger.dataset.source_kind = SourceKind::SyntheticScreen;
    challenger.dataset.logical_retained_bytes = 1_000_000_000;

    let run = archive_round(&mut archive, nomination, incumbent, challenger);
    assert!(!run.decision.promoted);
    let codes: Vec<&str> = run
        .comparison
        .violations
        .iter()
        .map(|violation| violation.code.as_str())
        .collect();
    for expected in [
        "synthetic_screen",
        "below_minimum_evidence",
        "unknown_memory_run",
        "challenger_gate_not_accepted",
    ] {
        assert!(codes.contains(&expected), "missing {expected} in {codes:?}");
    }
}

#[test]
fn incumbent_must_re_run_the_archived_champion() {
    let (_dir, mut archive) = seeded_archive();
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &["seed-run"]);
    let incumbent = common_evidence(
        "inc-1",
        Some("wrong-policy"),
        "holdout-1",
        &["case-1-a"],
        0.80,
    );
    let challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.95);
    let error = run_round(
        &mut archive,
        &qoredb_gate(),
        &qoredb_policy(),
        nomination,
        incumbent,
        challenger,
    )
    .expect_err("wrong incumbent must fail");
    assert!(error.to_string().contains("does not re-run"), "{error}");
    assert_eq!(archive.entries().unwrap().len(), 1);
}

#[test]
fn round_requires_a_seed_champion() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut archive = Archive::init(dir.path()).expect("archive");
    let nomination = support::nomination_for("n-1", &["train-1"], &["case-1-a"], &[]);
    let incumbent = common_evidence("inc-1", None, "holdout-1", &["case-1-a"], 0.80);
    let challenger = common_evidence("chg-1", Some("n-1"), "holdout-1", &["case-1-a"], 0.95);
    let error = run_round(
        &mut archive,
        &qoredb_gate(),
        &qoredb_policy(),
        nomination,
        incumbent,
        challenger,
    )
    .expect_err("missing champion");
    assert!(error.to_string().contains("seed it first"), "{error}");
}

#[test]
fn recursive_rounds_use_archive_memory_and_require_fresh_holdouts() {
    let (_dir, mut archive) = seeded_archive();
    let first = archive_round(
        &mut archive,
        support::nomination_for(
            "n-1",
            &["train-1"],
            &["case-1-a", "case-1-b"],
            &["seed-run"],
        ),
        common_evidence("inc-1", None, "holdout-1", &["case-1-a", "case-1-b"], 0.80),
        common_evidence(
            "chg-1",
            Some("n-1"),
            "holdout-1",
            &["case-1-a", "case-1-b"],
            0.84,
        ),
    );
    assert!(first.decision.promoted);
    let first_round_id = first.run_id.clone();

    let context = archive.context(&support::task()).unwrap();
    assert!(context.used_holdout_cases.contains("case-1-a"));
    assert!(context.training_exposure.contains("train-1"));
    assert_eq!(
        context.known_runs.get(&first_round_id),
        Some(&support::task())
    );

    let second = archive_round(
        &mut archive,
        support::nomination_for(
            "n-2",
            &["train-1", "case-1-a", "case-1-b", "train-2"],
            &["case-2-a"],
            &["seed-run", &first_round_id],
        ),
        common_evidence("inc-2", Some("n-1"), "holdout-2", &["case-2-a"], 0.84),
        common_evidence("chg-2", Some("n-2"), "holdout-2", &["case-2-a"], 0.88),
    );
    assert!(
        second.decision.promoted,
        "reasons: {:?}",
        second.decision.reasons
    );
    let champion = archive.champion_view(&support::task()).unwrap().unwrap();
    assert_eq!(champion.nomination_id.as_deref(), Some("n-2"));
    assert_eq!(archive.entries().unwrap().len(), 3);

    let third = archive_round(
        &mut archive,
        support::nomination_for(
            "n-3",
            &["train-1", "train-2", "case-2-a"],
            &["case-3-a"],
            &[&second.run_id],
        ),
        common_evidence("inc-3", Some("n-2"), "holdout-2", &["case-2-a"], 0.88),
        common_evidence("chg-3", Some("n-3"), "holdout-2", &["case-2-a"], 0.92),
    );
    assert!(!third.decision.promoted);
    assert!(
        third
            .comparison
            .violations
            .iter()
            .any(|violation| violation.code == "holdout_not_fresh"),
        "{:?}",
        third.comparison.violations
    );
    assert_eq!(archive.entries().unwrap().len(), 4);
}
