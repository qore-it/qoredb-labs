use qoredb_goals::{AssessmentOutcome, registry::Action};

use crate::support::{Fixture, build_release, event, pin, rev, review_approve_deploy, reviewed};

#[test]
fn rollback_requires_last_approved_predecessor_and_restores_chain() {
    let mut fixture = Fixture::new();
    let source = fixture.register_source("labs", &rev('a'), "src-chain");
    let mut at = 100;
    for (release, revision) in [("r1", rev('a')), ("r2", rev('b')), ("r3", rev('c'))] {
        build_release(&mut fixture, release, &source, &revision, &mut at, release);
    }
    for release in ["r1", "r2", "r3"] {
        review_approve_deploy(&mut fixture, release, &source, &mut at, release);
    }
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r3"));
    assert_eq!(state.predecessors, vec!["r1", "r2"]);

    assert!(
        fixture
            .try_record(event(
                "r3",
                &source,
                at,
                "rollback-skip-predecessor",
                Action::RolledBack { to: "r1".into() },
            ))
            .unwrap_err()
            .to_string()
            .contains("rollback must restore")
    );
    fixture.record_ok(event(
        "r3",
        &source,
        at + 10,
        "rollback-r3-to-r2",
        Action::RolledBack { to: "r2".into() },
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r2"));
    assert_eq!(state.predecessors, vec!["r1"]);
    assert!(state.releases["r3"].rolled_back);

    at = 240;
    assert!(
        fixture
            .try_record(event(
                "r3",
                &source,
                at,
                "rollback-inactive-again",
                Action::RolledBack { to: "r2".into() },
            ))
            .unwrap_err()
            .to_string()
            .contains("only the active release")
    );
    fixture.record_ok(event(
        "r1",
        &source,
        250,
        "r1-regression",
        Action::Regression {
            case: "reg-1".into(),
        },
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.releases["r1"].review, None);
    assert_eq!(state.releases["r1"].approval_sha256, None);
    assert_eq!(
        state.releases["r1"]
            .open_regressions
            .get("reg-1")
            .map(String::as_str),
        Some(pin("r1-regression").as_str())
    );
    fixture.record_ok(event(
        "r1",
        &source,
        260,
        "r1-resolution",
        Action::Resolved {
            case: "reg-1".into(),
        },
    ));
    assert!(
        fixture
            .try_record(event(
                "r2",
                &source,
                270,
                "rollback-to-unapproved-predecessor",
                Action::RolledBack { to: "r1".into() },
            ))
            .unwrap_err()
            .to_string()
            .contains("rollback must restore")
    );

    fixture.record_ok(event(
        "r1",
        &source,
        280,
        "r1-re-review",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    fixture.record_ok(event(
        "r1",
        &source,
        290,
        "r1-re-approval",
        Action::Approved,
    ));
    fixture.record_ok(event(
        "r2",
        &source,
        300,
        "rollback-r2-to-r1",
        Action::RolledBack { to: "r1".into() },
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r1"));
    assert!(state.predecessors.is_empty());
    assert!(state.releases["r2"].rolled_back);
    assert_eq!(
        state.releases["r1"].approval_sha256.as_deref(),
        Some(pin("r1-re-approval").as_str())
    );

    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                310,
                "rollback-missing-target",
                Action::RolledBack {
                    to: "missing".into()
                },
            ))
            .unwrap_err()
            .to_string()
            .contains("rollback must restore")
    );
    fixture.record_ok(event(
        "r1",
        &source,
        320,
        "rollback-r1-offline",
        Action::RolledBack {
            to: "offline".into(),
        },
    ));
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                330,
                "rollback-offline-again",
                Action::RolledBack {
                    to: "offline".into()
                },
            ))
            .unwrap_err()
            .to_string()
            .contains("only the active release")
    );
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active, None);
    assert!(state.predecessors.is_empty());
    assert!(state.releases["r1"].rolled_back);
}
