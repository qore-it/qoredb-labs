mod support;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use qoredb_goals::{
    Assessment, AssessmentOutcome, Evidence, PolicyChange, Profile, RoundRun, RunMode, SafetyCheck,
    SourceKind, TaskKey, VERIFIED_CASE_FRACTION, research_profile, runner_label,
};
use serde::Serialize;

fn file(dir: &Path, name: &str, value: &impl Serialize) -> String {
    let path = dir.join(name);
    fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
    path.to_str().unwrap().into()
}

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(args)
        .output()
        .unwrap()
}

fn passed(result: &Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn task() -> TaskKey {
    TaskKey::new("research.example", "regression-tests")
}

fn evidence(id: &str, nominee: Option<&str>, case: &str, label: &str, claimed: f64) -> Evidence {
    let mut evidence = support::evidence(id, nominee, case, &[case], claimed);
    evidence.task = task();
    evidence.verification = None;
    evidence.dataset.source_kind = SourceKind::SyntheticScreen;
    evidence.dataset.logical_retained_bytes = 0;
    evidence.modes = vec![RunMode::ControlledReplay];
    evidence.labels = vec![runner_label(id, case, label).unwrap()];
    evidence.metrics.insert(
        VERIFIED_CASE_FRACTION.into(),
        support::metric(claimed, "ratio"),
    );
    evidence.safety.push(SafetyCheck {
        name: "oracle_integrity".into(),
        passed: true,
    });
    evidence
}

#[test]
fn research_uses_heldout_labels_not_claimed_scores_and_recovers_advisory_memory() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let archive = dir.join("archive");
    let archive = archive.to_str().unwrap();
    let seed = file(
        dir,
        "seed.json",
        &evidence("seed", None, "seed-case", "accepted", 1.0),
    );
    passed(&cli(&[
        "seed",
        "--profile",
        "research",
        "--archive",
        archive,
        "--evidence",
        &seed,
    ]));

    for (id, case, strategy, accepted) in [
        ("lookback", "case-one", "recency", false),
        ("outcome", "case-two", "outcomes", true),
    ] {
        let mut candidate = support::nomination_for(id, &[], &[case], &["seed"]);
        candidate.task = task();
        candidate.predicted_effect.metric = VERIFIED_CASE_FRACTION.into();
        candidate.change = PolicyChange {
            retrieval: Some(strategy.into()),
            ..PolicyChange::default()
        };
        let nomination = file(dir, "nomination.json", &candidate);
        let (left, right) = if accepted {
            ("rejected", "accepted")
        } else {
            ("accepted", "rejected")
        };
        let actual = f64::from(u8::from(accepted));
        let incumbent = file(
            dir,
            "left.json",
            &evidence(&format!("{id}-left"), None, case, left, actual),
        );
        let challenger = file(
            dir,
            "right.json",
            &evidence(&format!("{id}-right"), Some(id), case, right, 1.0 - actual),
        );
        let result = cli(&[
            "round",
            "--profile",
            "research",
            "--archive",
            archive,
            "--nomination",
            &nomination,
            "--incumbent",
            &incumbent,
            "--challenger",
            &challenger,
            "--json",
        ]);
        passed(&result);
        let round: RoundRun = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(round.decision.promoted, accepted);
        assert_eq!(round.comparison.challenger_score, Some(actual));
    }

    let memory = cli(&[
        "memory",
        "--archive",
        archive,
        "--task",
        "research.example",
        "--failure-family",
        "regression-tests",
        "--json",
    ]);
    passed(&memory);
    let advice: serde_json::Value = serde_json::from_slice(&memory.stdout).unwrap();
    assert_eq!(advice[0]["strategy"], "outcomes");
    assert_eq!(advice[0]["promoted"], 1);
    assert_eq!(advice[1]["strategy"], "recency");
    assert_eq!(advice[1]["promoted"], 0);

    let product = cli(&["assess", "--evidence", &seed, "--json"]);
    assert_eq!(product.status.code(), Some(3));
    let assessment: Assessment = serde_json::from_slice(&product.stdout).unwrap();
    assert_eq!(assessment.gate, "qoredb.multi-pb.v1");
    assert_eq!(assessment.outcome, AssessmentOutcome::Refuted);
}

#[test]
fn custom_profile_must_be_explicit_and_cannot_impersonate_the_product_gate() {
    let tmp = tempfile::tempdir().unwrap();
    let mut profile = research_profile();
    profile.gate.domain = "research.personal-workflow".into();
    let path = file(tmp.path(), "profile.json", &profile);
    let accepted = cli(&["profile", "--profile", &path]);
    passed(&accepted);
    let loaded: Profile = serde_json::from_slice(&accepted.stdout).unwrap();
    assert_eq!(loaded, profile);
    profile.gate.domain = "qoredb.multi-pb".into();
    let path = file(tmp.path(), "imposter.json", &profile);
    let refused = cli(&["profile", "--profile", &path]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("must use research.*"));
}

#[test]
fn screen_intake_cannot_become_capacity_evidence_even_with_an_inflated_counter() {
    let tmp = tempfile::tempdir().unwrap();
    let screen = file(
        tmp.path(),
        "screen.json",
        &serde_json::json!({
            "screen": "reduced-synthetic", "claim": "none", "ok": true,
            "logical_vs_physical": {
                "logical_payload_bytes": 2_000_000_000_000_001_u64, "stored_frame_bytes": 7
            }
        }),
    );
    let observed = cli(&["assess", "--screen", &screen, "--json"]);
    assert_eq!(observed.status.code(), Some(3));
    let receipt: serde_json::Value = serde_json::from_slice(&observed.stdout).unwrap();
    assert_eq!(receipt["gate"], "qoredb.multi-pb.v1");
    assert_eq!(receipt["outcome"], "refuted");
    assert_eq!(receipt["screen_reported_ok"], true);
    assert_eq!(receipt["below_capacity_floor"], false);
    assert_eq!(
        receipt["report_sha256"],
        qoredb_goals::canonical::sha256_hex(&fs::read(screen).unwrap())
    );
}
