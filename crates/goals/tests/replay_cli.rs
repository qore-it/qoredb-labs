mod replay_cli_support;

use std::fs;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::replay::verify_replay;
use qoredb_goals::{RoundRun, RunMode, SourceKind};

use replay_cli_support::{
    cli, context, context_bytes, fixture, nomination, passed, run_verify, write_json,
};

#[test]
fn cli_exact_replay_promotes_then_refuses_a_reused_holdout() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let archive = dir.join("archive");
    let archive = archive.to_str().unwrap();

    let seed_reference_path = fixture("seed.reference.json");
    let seed_reference = fs::read(&seed_reference_path).unwrap();
    let seed_context = write_json(
        dir,
        "seed.context.json",
        &context("seed-replay", None, &seed_reference, 100),
    );
    let seed_evidence_path = dir.join("seed.evidence.json");
    let seed = run_verify(
        &seed_reference_path,
        &fixture("seed.answers.json"),
        &seed_context,
        &seed_evidence_path,
    );
    assert_eq!(seed.report.case_count, 2);
    assert_eq!(seed.report.accepted, 2);
    assert_eq!(seed.report.missing_answers, 0);
    assert_eq!(
        seed.evidence.dataset.source_kind,
        SourceKind::SyntheticScreen
    );
    assert_eq!(seed.evidence.dataset.logical_retained_bytes, 0);
    assert_eq!(seed.evidence.modes, vec![RunMode::ControlledReplay]);
    assert_eq!(seed.evidence.outcomes.independently_accepted, 2);

    passed(&cli(&[
        "seed",
        "--profile",
        "research",
        "--archive",
        archive,
        "--evidence",
        seed_evidence_path.to_str().unwrap(),
        "--json",
    ]));

    let fresh_reference_path = fixture("fresh.reference.json");
    let fresh_reference = fs::read(&fresh_reference_path).unwrap();
    let incumbent_context = write_json(
        dir,
        "inc.context.json",
        &context("inc-replay", None, &fresh_reference, 100),
    );
    let challenger_context = write_json(
        dir,
        "chg.context.json",
        &context("chg-replay", Some("n-replay-1"), &fresh_reference, 100),
    );
    let incumbent_evidence_path = dir.join("inc.evidence.json");
    let challenger_evidence_path = dir.join("chg.evidence.json");
    let incumbent = run_verify(
        &fresh_reference_path,
        &fixture("fresh.incumbent.answers.json"),
        &incumbent_context,
        &incumbent_evidence_path,
    );
    let challenger = run_verify(
        &fresh_reference_path,
        &fixture("fresh.challenger.answers.json"),
        &challenger_context,
        &challenger_evidence_path,
    );
    assert_eq!(incumbent.report.accepted, 2);
    assert_eq!(challenger.report.accepted, 4);

    let holdout: Vec<String> = challenger.evidence.holdout.case_digests.clone();
    let nomination_path = write_json(
        dir,
        "nomination-1.json",
        &nomination("n-replay-1", &holdout),
    );
    let output = cli(&[
        "round",
        "--profile",
        "research",
        "--archive",
        archive,
        "--nomination",
        &nomination_path,
        "--incumbent",
        incumbent_evidence_path.to_str().unwrap(),
        "--challenger",
        challenger_evidence_path.to_str().unwrap(),
        "--json",
    ]);
    passed(&output);
    let round: RoundRun = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        round.decision.promoted,
        "reasons: {:?}",
        round.decision.reasons
    );
    assert_eq!(round.comparison.incumbent_score, Some(0.5));
    assert_eq!(round.comparison.challenger_score, Some(1.0));
    let history = cli(&["history", "--archive", archive, "--json"]);
    passed(&history);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&history.stdout).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["kind"], "round");
    assert_eq!(rows[1]["promoted"], true);

    let incumbent_context = write_json(
        dir,
        "inc2.context.json",
        &context("inc2-replay", Some("n-replay-1"), &fresh_reference, 100),
    );
    let challenger_context = write_json(
        dir,
        "chg2.context.json",
        &context("chg2-replay", Some("n-replay-2"), &fresh_reference, 100),
    );
    let incumbent_evidence_path = dir.join("inc2.evidence.json");
    let challenger_evidence_path = dir.join("chg2.evidence.json");
    run_verify(
        &fresh_reference_path,
        &fixture("round2.incumbent.answers.json"),
        &incumbent_context,
        &incumbent_evidence_path,
    );
    run_verify(
        &fresh_reference_path,
        &fixture("round2.challenger.answers.json"),
        &challenger_context,
        &challenger_evidence_path,
    );
    let nomination_path = write_json(
        dir,
        "nomination-2.json",
        &nomination("n-replay-2", &holdout),
    );
    let output = cli(&[
        "round",
        "--profile",
        "research",
        "--archive",
        archive,
        "--nomination",
        &nomination_path,
        "--incumbent",
        incumbent_evidence_path.to_str().unwrap(),
        "--challenger",
        challenger_evidence_path.to_str().unwrap(),
        "--json",
    ]);
    passed(&output);
    let round: RoundRun = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!round.decision.promoted);
    assert!(
        round
            .decision
            .reasons
            .iter()
            .any(|reason| reason.contains("holdout_not_fresh")),
        "reasons: {:?}",
        round.decision.reasons
    );
    assert!(
        round
            .decision
            .reasons
            .iter()
            .any(|reason| reason.contains("holdout_cases_not_fresh")),
        "reasons: {:?}",
        round.decision.reasons
    );
    let history = cli(&["history", "--archive", archive, "--json"]);
    passed(&history);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&history.stdout).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2]["kind"], "round");
    assert_eq!(rows[2]["promoted"], false);

    let exported = fs::read_to_string(&challenger_evidence_path).unwrap();
    for secret in [
        "bonjour",
        "hallo",
        "hola",
        "ciao",
        "adios",
        "expected_answer",
        "Translate 'hello' into French.",
        "Translate 'hello' into German.",
    ] {
        assert!(!exported.contains(secret), "evidence leaked {secret}");
    }
    assert!(!exported.contains("\"answer\""));
    assert!(!exported.contains("\"input\""));
}

#[test]
fn cli_rekeyed_and_reanswered_holdout_cannot_bypass_archive_freshness() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let archive = dir.join("archive");
    let archive = archive.to_str().unwrap();

    let seed_reference_path = fixture("rekey.seed.reference.json");
    let seed_reference = fs::read(&seed_reference_path).unwrap();
    let seed_context = write_json(
        dir,
        "rekey-seed.context.json",
        &context("rekey-seed", None, &seed_reference, 100),
    );
    let seed_evidence_path = dir.join("rekey-seed.evidence.json");
    let seed = run_verify(
        &seed_reference_path,
        &fixture("rekey.seed.answers.json"),
        &seed_context,
        &seed_evidence_path,
    );
    assert_eq!(seed.report.accepted, 1);
    passed(&cli(&[
        "seed",
        "--profile",
        "research",
        "--archive",
        archive,
        "--evidence",
        seed_evidence_path.to_str().unwrap(),
        "--json",
    ]));

    let rekeyed_reference_path = fixture("rekey.reference.json");
    let rekeyed_reference = fs::read(&rekeyed_reference_path).unwrap();
    let incumbent_context = write_json(
        dir,
        "rekey-inc.context.json",
        &context("rekey-inc", None, &rekeyed_reference, 100),
    );
    let challenger_context = write_json(
        dir,
        "rekey-chg.context.json",
        &context("rekey-chg", Some("n-rekey-1"), &rekeyed_reference, 100),
    );
    let incumbent_evidence_path = dir.join("rekey-inc.evidence.json");
    let challenger_evidence_path = dir.join("rekey-chg.evidence.json");
    let incumbent = run_verify(
        &rekeyed_reference_path,
        &fixture("rekey.incumbent.answers.json"),
        &incumbent_context,
        &incumbent_evidence_path,
    );
    let challenger = run_verify(
        &rekeyed_reference_path,
        &fixture("rekey.challenger.answers.json"),
        &challenger_context,
        &challenger_evidence_path,
    );
    assert_eq!(incumbent.report.accepted, 1);
    assert_eq!(challenger.report.accepted, 1);
    assert_eq!(
        seed.evidence.holdout.case_digests,
        challenger.evidence.holdout.case_digests
    );
    assert_eq!(
        challenger.report.case_digests[0],
        sha256_hex(b"What is 2 + 2?")
    );
    assert_ne!(challenger.report.case_digests[0], sha256_hex(b"four"));

    let holdout = challenger.evidence.holdout.case_digests.clone();
    let nomination_path = write_json(
        dir,
        "rekey-nomination.json",
        &nomination("n-rekey-1", &holdout),
    );
    let output = cli(&[
        "round",
        "--profile",
        "research",
        "--archive",
        archive,
        "--nomination",
        &nomination_path,
        "--incumbent",
        incumbent_evidence_path.to_str().unwrap(),
        "--challenger",
        challenger_evidence_path.to_str().unwrap(),
        "--json",
    ]);
    passed(&output);
    let round: RoundRun = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!round.decision.promoted);
    assert!(
        round
            .decision
            .reasons
            .iter()
            .any(|reason| reason.contains("holdout_not_fresh")),
        "reasons: {:?}",
        round.decision.reasons
    );
    assert!(
        round
            .decision
            .reasons
            .iter()
            .any(|reason| reason.contains("holdout_cases_not_fresh")),
        "reasons: {:?}",
        round.decision.reasons
    );

    let exported = fs::read_to_string(&challenger_evidence_path).unwrap();
    for secret in ["What is 2 + 2?", "four", "expected_answer"] {
        assert!(!exported.contains(secret), "evidence leaked {secret}");
    }
    assert!(!exported.contains("\"answer\""));
    assert!(!exported.contains("\"input\""));
}

#[test]
fn another_domain_fixture_uses_only_reference_and_answers() {
    let reference = fs::read(fixture("fresh.reference.json")).unwrap();
    let answers = fs::read(fixture("fresh.empty.answers.json")).unwrap();
    let ctx = context_bytes(&context("empty-replay", None, &reference, 100));
    let verification = verify_replay(&reference, &answers, &ctx).unwrap();
    assert_eq!(verification.report.case_count, 4);
    assert_eq!(verification.report.accepted, 0);
    assert_eq!(verification.report.missing_answers, 4);
    assert_eq!(verification.evidence.task.task, "research.replay-example");
    assert_eq!(
        verification.evidence.dataset.source_kind,
        SourceKind::SyntheticScreen
    );
    assert_eq!(verification.evidence.dataset.logical_retained_bytes, 0);
}
