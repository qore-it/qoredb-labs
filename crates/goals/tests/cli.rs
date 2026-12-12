mod support;

use std::fs;
use std::process::Command;

use qoredb_goals::{Archive, Assessment, AssessmentOutcome, GateSpec, RoundRun, seed};
use tempfile::TempDir;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_qoredb-goals")
}

fn write_json<T: serde::Serialize>(dir: &TempDir, name: &str, value: &T) -> String {
    let path = dir.path().join(name);
    fs::write(&path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
    path.to_string_lossy().into_owned()
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("run qoredb-goals")
}

#[test]
fn assess_cli_accepts_complete_and_exits_three_for_screen() {
    let dir = tempfile::tempdir().unwrap();
    let evidence = support::evidence("cli-complete", None, "snapshot-cli", &["case-cli"], 0.8);
    let path = write_json(&dir, "evidence.json", &evidence);
    let output = run(&["assess", "--evidence", &path, "--json"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let assessment: Assessment = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(assessment.outcome, AssessmentOutcome::EligibleForReview);

    let mut screen = support::evidence("cli-screen", None, "snapshot-screen", &["screen"], 0.99);
    screen.dataset.source_kind = qoredb_goals::SourceKind::SyntheticScreen;
    screen.dataset.logical_retained_bytes = 10_000;
    let screen_path = write_json(&dir, "screen.json", &screen);
    let output = run(&["assess", "--evidence", &screen_path, "--json"]);
    assert_eq!(output.status.code(), Some(3));
    let assessment: Assessment = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
}

#[test]
fn gate_cli_exposes_the_checklist() {
    let output = run(&["gate", "--json"]);
    assert!(output.status.success());
    let gate: GateSpec = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(gate.id(), "qoredb.multi-pb.v1");
    assert_eq!(gate.checks.len(), 49);
    assert!(
        gate.checks
            .iter()
            .any(|check| check.id == "logical_floor_multi_pb")
    );
}

#[test]
fn round_and_history_cli_archive_the_decision() {
    let dir = tempfile::tempdir().unwrap();
    let archive_path = dir.path().join("archive");
    let mut archive = Archive::init(&archive_path).unwrap();
    let seed_evidence = support::evidence("cli-seed", None, "seed-snap", &["seed-case"], 0.70);
    seed(&mut archive, &qoredb_goals::qoredb_gate(), seed_evidence).unwrap();
    drop(archive);

    let nomination =
        support::nomination_for("n-cli", &["train-cli"], &["case-cli-a"], &["cli-seed"]);
    let incumbent = support::evidence("cli-inc", None, "snap-cli-1", &["case-cli-a"], 0.80);
    let challenger = support::evidence(
        "cli-chg",
        Some("n-cli"),
        "snap-cli-1",
        &["case-cli-a"],
        0.86,
    );
    let nomination_path = write_json(&dir, "nomination.json", &nomination);
    let incumbent_path = write_json(&dir, "incumbent.json", &incumbent);
    let challenger_path = write_json(&dir, "challenger.json", &challenger);
    let output = run(&[
        "round",
        "--archive",
        archive_path.to_str().unwrap(),
        "--nomination",
        &nomination_path,
        "--incumbent",
        &incumbent_path,
        "--challenger",
        &challenger_path,
        "--json",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let round: RoundRun = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        round.decision.promoted,
        "reasons: {:?}",
        round.decision.reasons
    );

    let output = run(&[
        "history",
        "--archive",
        archive_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(output.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["kind"], "seed");
    assert_eq!(rows[1]["kind"], "round");
    assert!(rows.iter().all(|row| row["gate"] == "qoredb.multi-pb.v1"));
    assert_eq!(rows[1]["promoted"], true);
}

#[test]
fn malformed_nomination_with_a_result_field_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut value = serde_json::to_value(support::nomination_for(
        "n-bad",
        &["train"],
        &["holdout"],
        &[],
    ))
    .unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("holdout_score".into(), serde_json::json!(0.99));
    let path = write_json(&dir, "bad-nomination.json", &value);
    let evidence = support::evidence("e", None, "s", &["holdout"], 0.8);
    let evidence_path = write_json(&dir, "evidence.json", &evidence);
    let archive = dir.path().join("archive");
    let output = run(&[
        "round",
        "--archive",
        archive.to_str().unwrap(),
        "--nomination",
        &path,
        "--incumbent",
        &evidence_path,
        "--challenger",
        &evidence_path,
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown field"));
}
