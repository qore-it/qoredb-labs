use qoredb_goals::{AssessmentOutcome, registry::Action};

use crate::support::{
    Fixture, INSTALLATION, build_release, built, event, pin, rev, review_approve_deploy, reviewed,
};

#[test]
fn full_lifecycle_single_active_and_offline_rollback() {
    let mut fixture = Fixture::new();
    let source_one = fixture.register_source("labs", &rev('a'), "src-one");
    let source_two = fixture.register_source("labs-next", &rev('b'), "src-two");

    fixture.record_ok(event(
        "r1",
        &source_one,
        100,
        "r1-build",
        built(&rev('a'), "r1-binary"),
    ));
    fixture.record_ok(event(
        "r2",
        &source_one,
        110,
        "r2-build",
        built(&rev('b'), "r2-binary"),
    ));
    fixture.record_ok(event(
        "r3",
        &source_two,
        120,
        "r3-build",
        built(&rev('c'), "r3-binary"),
    ));

    let snapshot = fixture.inspect();
    assert_eq!(snapshot.sources.total, 2);
    assert_eq!(snapshot.sources.head, fixture.source_head);
    let state = snapshot.production.unwrap();
    assert_eq!(state.installation.as_deref(), Some(INSTALLATION));
    assert_eq!(state.last_at, 120);
    assert_eq!(state.active, None);
    assert!(state.predecessors.is_empty());
    assert_eq!(state.releases.len(), 3);
    assert_eq!(state.releases["r1"].source_name, "labs");
    assert_eq!(state.releases["r1"].source_sha256, source_one);
    assert_eq!(state.releases["r1"].production_revision, rev('a'));
    assert_eq!(state.releases["r1"].binary_sha256, pin("r1-binary"));
    assert_eq!(state.releases["r1"].build_evidence_sha256, pin("r1-build"));
    assert_eq!(state.releases["r1"].review, None);
    assert_eq!(state.releases["r1"].approval_sha256, None);
    assert!(state.releases["r1"].open_regressions.is_empty());
    assert!(!state.releases["r1"].rolled_back);
    assert_eq!(state.releases["r2"].source_sha256, source_one);
    assert_eq!(state.releases["r3"].source_name, "labs-next");
    assert_eq!(state.releases["r3"].source_sha256, source_two);

    let before = fixture.history_head.clone();
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source_one,
                121,
                "r1-rebuild",
                built(&rev('d'), "r1-rebuilt-binary"),
            ))
            .unwrap_err()
            .to_string()
            .contains("cannot be rebuilt")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event(
        "r1",
        &source_one,
        130,
        "r1-review-incomplete",
        reviewed(AssessmentOutcome::Incomplete),
    ));
    let before = fixture.history_head.clone();
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source_one,
                131,
                "r1-approve-early",
                Action::Approved
            ))
            .unwrap_err()
            .to_string()
            .contains("approval requires")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event(
        "r1",
        &source_one,
        140,
        "r1-review-eligible",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    fixture.record_ok(event(
        "r1",
        &source_one,
        150,
        "r1-approval",
        Action::Approved,
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(
        state.releases["r1"].review,
        Some(AssessmentOutcome::EligibleForReview)
    );
    assert_eq!(
        state.releases["r1"].approval_sha256.as_deref(),
        Some(pin("r1-approval").as_str())
    );

    let before = fixture.history_head.clone();
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source_one,
                160,
                "r1-approval-dup",
                Action::Approved
            ))
            .unwrap_err()
            .to_string()
            .contains("approval requires")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event("r1", &source_one, 170, "r1-deploy", Action::Deployed));
    let mut at = 180;
    review_approve_deploy(&mut fixture, "r2", &source_one, &mut at, "r2");

    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r2"));
    assert_eq!(state.predecessors, vec!["r1"]);
    assert_eq!(state.last_at, 200);

    let before = fixture.history_head.clone();
    for (release, source, evidence, expected) in [
        ("r1", source_one.as_str(), "r1-redeploy", "predecessor"),
        (
            "r2",
            source_one.as_str(),
            "r2-redeploy",
            "new approved release",
        ),
        (
            "r3",
            source_two.as_str(),
            "r3-deploy-unapproved",
            "new approved release",
        ),
    ] {
        let error = fixture
            .try_record(event(release, source, 210, evidence, Action::Deployed))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{release}: {error}");
        assert_eq!(fixture.history_head, before);
    }

    assert!(
        fixture
            .try_record(event(
                "r2",
                &source_one,
                220,
                "rollback-wrong-target",
                Action::RolledBack { to: "r3".into() },
            ))
            .unwrap_err()
            .to_string()
            .contains("rollback must restore")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source_one,
                220,
                "rollback-not-active",
                Action::RolledBack {
                    to: "offline".into()
                },
            ))
            .unwrap_err()
            .to_string()
            .contains("only the active release")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event(
        "r2",
        &source_one,
        230,
        "rollback-r2-to-r1",
        Action::RolledBack { to: "r1".into() },
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r1"));
    assert!(state.predecessors.is_empty());
    assert!(state.releases["r2"].rolled_back);
    assert_eq!(state.releases["r2"].review, None);
    assert_eq!(state.releases["r2"].approval_sha256, None);
    assert_eq!(
        state.releases["r1"].approval_sha256.as_deref(),
        Some(pin("r1-approval").as_str())
    );

    let before = fixture.history_head.clone();
    assert!(
        fixture
            .try_record(event(
                "r2",
                &source_one,
                240,
                "r2-review-after-rollback",
                reviewed(AssessmentOutcome::EligibleForReview),
            ))
            .unwrap_err()
            .to_string()
            .contains("after rollback")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event(
        "r1",
        &source_one,
        250,
        "r1-rollback-offline",
        Action::RolledBack {
            to: "offline".into(),
        },
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active, None);
    assert!(state.predecessors.is_empty());
    assert!(state.releases["r1"].rolled_back);
    assert_eq!(state.releases["r1"].review, None);
    assert_eq!(state.releases["r1"].approval_sha256, None);

    let mut at = 260;
    review_approve_deploy(&mut fixture, "r3", &source_two, &mut at, "r3");
    let snapshot = fixture.inspect();
    let state = snapshot.production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r3"));
    assert!(state.predecessors.is_empty());
    assert_eq!(state.last_at, 280);
    assert!(state.releases["r3"].approval_sha256.is_some());
    let events = snapshot.events.unwrap();
    assert_eq!(events.total, 15);
    assert_eq!(events.head, fixture.history_head);
    assert_eq!(events.entries.len(), 15);
    for (index, entry) in events.entries.iter().enumerate() {
        assert_eq!(entry.sequence, index as u64 + 1);
    }
    assert_eq!(events.entries[14].item.release, "r3");
    assert!(matches!(events.entries[14].item.action, Action::Deployed));
}

#[test]
fn builds_bind_to_exact_source_pins_and_cannot_rebind() {
    let mut fixture = Fixture::new();
    let first = fixture.register_source("labs", &rev('a'), "src-first");
    let second = fixture.register_source("labs-next", &rev('b'), "src-second");
    let mut at = 100;
    build_release(&mut fixture, "r1", &first, &rev('a'), &mut at, "r1");
    build_release(&mut fixture, "r2", &first, &rev('b'), &mut at, "r2");
    build_release(&mut fixture, "r3", &second, &rev('c'), &mut at, "r3");

    let snapshot = fixture.inspect();
    let state = snapshot.production.unwrap();
    assert_eq!(state.releases.len(), 3);
    assert_eq!(state.releases["r1"].source_name, "labs");
    assert_eq!(state.releases["r2"].source_name, "labs");
    assert_eq!(state.releases["r1"].source_sha256, first);
    assert_eq!(state.releases["r2"].source_sha256, first);
    assert_eq!(state.releases["r3"].source_name, "labs-next");
    assert_eq!(state.releases["r3"].source_sha256, second);
    assert_ne!(first, second);

    assert!(
        fixture
            .try_record(event(
                "r1",
                &first,
                130,
                "r1-rebuild",
                built(&rev('d'), "r1-binary-again"),
            ))
            .unwrap_err()
            .to_string()
            .contains("cannot be rebuilt")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &second,
                130,
                "r1-review-wrong-source",
                reviewed(AssessmentOutcome::EligibleForReview),
            ))
            .unwrap_err()
            .to_string()
            .contains("event refers to a different source")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &pin("unregistered-source"),
                130,
                "r1-review-unknown-source",
                reviewed(AssessmentOutcome::EligibleForReview),
            ))
            .unwrap_err()
            .to_string()
            .contains("production references unknown source")
    );
    assert!(
        fixture
            .try_record(event(
                "r4",
                &pin("unregistered-source"),
                130,
                "r4-build-unknown-source",
                built(&rev('d'), "r4-binary"),
            ))
            .unwrap_err()
            .to_string()
            .contains("production references unknown source")
    );
    let snapshot = fixture.inspect();
    assert_eq!(snapshot.events.unwrap().total, 3);
    assert_eq!(at, 130);
}
