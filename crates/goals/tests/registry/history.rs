use qoredb_goals::{AssessmentOutcome, registry::Action};

use crate::support::{
    Fixture, INSTALLATION, built, entry_names, event, event_for, pin, rev, reviewed,
};

#[test]
fn history_orders_events_and_scopes_installation_and_identity() {
    let mut fixture = Fixture::new();
    let source = fixture.register_source("labs", &rev('a'), "src-history");
    let before = fixture.history_head.clone();
    fixture.record_ok(event(
        "r1",
        &source,
        100,
        "r1-build",
        built(&rev('a'), "r1-binary"),
    ));
    let after_build = fixture.history_head.clone();
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.installation.as_deref(), Some(INSTALLATION));
    assert_eq!(state.last_at, 100);

    let reversed = event(
        "r1",
        &source,
        99,
        "r1-reversed-time",
        reviewed(AssessmentOutcome::Incomplete),
    );
    let error = fixture.try_record(reversed).unwrap_err().to_string();
    assert!(error.contains("reversed event time"), "{error}");
    assert_eq!(fixture.history_head, after_build);

    let error = fixture
        .try_record(event(
            "r9",
            &source,
            0,
            "r9-zero-time",
            built(&rev('b'), "r9-binary"),
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("reversed event time"), "{error}");
    let error = fixture
        .try_record(event_for(
            "bad installation",
            "r1",
            &source,
            110,
            "bad-install",
            reviewed(AssessmentOutcome::Refuted),
        ))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("installation may contain only ASCII"),
        "{error}"
    );
    let error = fixture
        .try_record(event(
            "bad/release",
            &source,
            110,
            "bad-release",
            Action::Approved,
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("release may contain only ASCII"), "{error}");
    let error = fixture
        .try_record(event(
            "offline",
            &source,
            110,
            "offline-release",
            built(&rev('b'), "offline-binary"),
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("reserved release name"), "{error}");

    let mut wrong_schema = event(
        "r1",
        &source,
        110,
        "wrong-event-schema",
        reviewed(AssessmentOutcome::Incomplete),
    );
    wrong_schema.schema = "qoredb/production-event/v2".into();
    let error = fixture.try_record(wrong_schema).unwrap_err().to_string();
    assert!(error.contains("wrong production event schema"), "{error}");

    let mut bad_evidence = event(
        "r1",
        &source,
        110,
        "bad-evidence-pin",
        reviewed(AssessmentOutcome::Incomplete),
    );
    bad_evidence.evidence_sha256 = "0".repeat(64);
    let error = fixture.try_record(bad_evidence).unwrap_err().to_string();
    assert!(error.contains("bad production evidence pin"), "{error}");

    let mut source_as_evidence = event(
        "r1",
        &source,
        110,
        "evidence-equals-source",
        reviewed(AssessmentOutcome::Incomplete),
    );
    source_as_evidence.evidence_sha256 = source.clone();
    let error = fixture
        .try_record(source_as_evidence)
        .unwrap_err()
        .to_string();
    assert!(error.contains("bad production evidence pin"), "{error}");
    assert_eq!(fixture.history_head, after_build);

    fixture.record_ok(event(
        "r1",
        &source,
        100,
        "r1-incomplete-same-time",
        reviewed(AssessmentOutcome::Incomplete),
    ));
    let after_review = fixture.history_head.clone();
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.last_at, 100);
    assert_eq!(
        state.releases["r1"].review,
        Some(AssessmentOutcome::Incomplete)
    );

    let error = fixture
        .try_record(event_for(
            "prod-node-2",
            "r1",
            &source,
            100,
            "installation-mismatch",
            reviewed(AssessmentOutcome::Refuted),
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("scoped to one installation"), "{error}");

    let error = fixture
        .try_record(event(
            "r1",
            &source,
            99,
            "r1-reversed-after-review",
            reviewed(AssessmentOutcome::Refuted),
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("reversed event time"), "{error}");
    assert_eq!(fixture.history_head, after_review);
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.installation.as_deref(), Some(INSTALLATION));
    assert_eq!(state.last_at, 100);
    assert_eq!(
        state.releases["r1"].review,
        Some(AssessmentOutcome::Incomplete)
    );
    assert_eq!(entry_names(&fixture.history).len(), 2);
    assert_ne!(before, after_build);
}

#[test]
fn history_matches_release_source_evidence_and_build_identity() {
    let mut fixture = Fixture::new();
    let source_one = fixture.register_source("labs", &rev('a'), "src-match-one");
    let source_two = fixture.register_source("labs-next", &rev('b'), "src-match-two");
    fixture.record_ok(event(
        "r1",
        &source_one,
        100,
        "r1-build",
        built(&rev('a'), "r1-binary"),
    ));
    let head = fixture.history_head.clone();

    for (tag, action) in [
        (
            "ghost-review",
            reviewed(AssessmentOutcome::EligibleForReview),
        ),
        ("ghost-approve", Action::Approved),
        ("ghost-deploy", Action::Deployed),
        (
            "ghost-rollback",
            Action::RolledBack {
                to: "offline".into(),
            },
        ),
        (
            "ghost-regression",
            Action::Regression {
                case: "case".into(),
            },
        ),
        (
            "ghost-resolve",
            Action::Resolved {
                case: "case".into(),
            },
        ),
    ] {
        let error = fixture
            .try_record(event("ghost", &source_one, 100, tag, action))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("no build for this release"),
            "{tag}: {error}"
        );
    }

    let error = fixture
        .try_record(event(
            "r1",
            &source_two,
            110,
            "r1-wrong-source",
            reviewed(AssessmentOutcome::EligibleForReview),
        ))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("event refers to a different source"),
        "{error}"
    );
    let error = fixture
        .try_record(event(
            "r1",
            &pin("never-registered"),
            110,
            "r1-unknown-source",
            reviewed(AssessmentOutcome::EligibleForReview),
        ))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("production references unknown source"),
        "{error}"
    );

    let error = fixture
        .try_record(event(
            "r2",
            &source_one,
            110,
            "r1-build",
            built(&rev('b'), "r2-binary"),
        ))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("production evidence already recorded"),
        "{error}"
    );

    let error = fixture
        .try_record(event(
            "r-bad-rev",
            &source_one,
            110,
            "bad-revision-upper",
            built(&"A".repeat(40), "bad-rev-binary"),
        ))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("nonzero full lowercase commit ID"),
        "{error}"
    );
    let error = fixture
        .try_record(event(
            "r-bad-rev",
            &source_one,
            110,
            "bad-revision-zero",
            built(&"0".repeat(40), "bad-zero-binary"),
        ))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("nonzero full lowercase commit ID"),
        "{error}"
    );
    let error = fixture
        .try_record(event(
            "r-bad-bin",
            &source_one,
            110,
            "bad-binary-case",
            Action::Built {
                production_revision: rev('b'),
                binary_sha256: "A".repeat(64),
            },
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid build identity"), "{error}");
    let self_evidence = pin("bad-binary-evidence");
    let error = fixture
        .try_record(event(
            "r-bad-bin",
            &source_one,
            110,
            "bad-binary-evidence",
            Action::Built {
                production_revision: rev('b'),
                binary_sha256: self_evidence,
            },
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid build identity"), "{error}");
    let error = fixture
        .try_record(event(
            "r-bad-bin",
            &source_one,
            110,
            "bad-binary-source",
            Action::Built {
                production_revision: rev('b'),
                binary_sha256: source_one.clone(),
            },
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("invalid build identity"), "{error}");

    assert_eq!(fixture.history_head, head);
    let snapshot = fixture.inspect();
    assert_eq!(snapshot.events.unwrap().total, 1);
    let state = snapshot.production.unwrap();
    assert_eq!(state.releases.len(), 1);
    assert!(state.releases.contains_key("r1"));
    assert_eq!(state.releases["r1"].source_sha256, source_one);
    assert_eq!(entry_names(&fixture.history).len(), 1);
}
