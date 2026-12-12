mod support;

use qoredb_goals::{
    ArchitectureChange, Nomination, PolicyChange, RoundContext, canonical::sha256_hex,
    evaluate_round, qoredb_gate, qoredb_policy,
};

fn contrast() -> Nomination {
    let mut candidate = support::nomination_for("design", &[], &["case"], &[]);
    candidate.change = PolicyChange {
        architecture: Some(ArchitectureChange {
            plan_sha256: sha256_hex(b"test-plan"),
            strongest_control: "independent indexes with exact delta validation".into(),
            binding_constraint: "joint reads wait for multiple progress frontiers".into(),
            mechanism: "reuse one interval across affected observations".into(),
            displaced_work: "construct and validate interval plus exact fallback".into(),
            distinguishing_case: "transient phantom with a lagging search index".into(),
            stop_if: "wrong answer or no reduction in barriers at matched cost".into(),
        }),
        ..PolicyChange::default()
    };
    candidate.hypothesis = "a shared interval removes a progress barrier".into();
    candidate
}

#[test]
fn structural_contrasts_cannot_claim_results_or_mix_in_a_method_change() {
    let mut candidate = contrast();
    candidate.validate().unwrap();
    let mut json = serde_json::to_value(&candidate).unwrap();
    json["change"]["architecture"]["novelty_score"] = 1.0.into();
    assert!(serde_json::from_value::<Nomination>(json).is_err());
    candidate.change.retrieval = Some("recency".into());
    assert!(candidate.validate().is_err());
    candidate.change.retrieval = None;
    candidate.change.architecture.as_mut().unwrap().stop_if = " ".into();
    assert!(
        candidate
            .validate()
            .unwrap_err()
            .to_string()
            .contains("stop_if")
    );
    let mut repeated = contrast();
    let design = repeated.change.architecture.as_mut().unwrap();
    design.mechanism = design.strongest_control.clone();
    assert!(repeated.validate().is_err());
}

#[test]
fn even_two_matching_runs_cannot_substitute_a_different_plan() {
    let incumbent = support::evidence("base", None, "snap", &["case"], 0.50);
    let challenger = support::evidence("new", Some("design"), "snap", &["case"], 0.80);
    let assess = |candidate: &Nomination| {
        evaluate_round(
            &qoredb_gate(),
            &qoredb_policy(),
            candidate,
            &incumbent,
            &challenger,
            &RoundContext::default(),
        )
        .unwrap()
    };
    let mut candidate = contrast();
    assert!(assess(&candidate).decision.promoted);
    candidate.change.architecture.as_mut().unwrap().plan_sha256 = sha256_hex(b"different");
    let result = assess(&candidate);
    assert!(!result.decision.promoted);
    assert_eq!(
        result
            .comparison
            .violations
            .iter()
            .filter(|v| v.code == "architecture_plan_mismatch")
            .count(),
        2
    );
}
