use qoredb_goals::{AssessmentOutcome, registry::Action};

use crate::support::{Fixture, build_release, event, pin, rev, reviewed};

#[test]
fn regression_and_resolution_invalidate_approval_and_require_fresh_review() {
    let mut fixture = Fixture::new();
    let source = fixture.register_source("labs", &rev('a'), "src-regression");
    let mut at = 100;
    build_release(&mut fixture, "r1", &source, &rev('a'), &mut at, "r1");
    fixture.record_ok(event(
        "r1",
        &source,
        110,
        "r1-review",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    fixture.record_ok(event("r1", &source, 120, "r1-approval", Action::Approved));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(
        state.releases["r1"].approval_sha256.as_deref(),
        Some(pin("r1-approval").as_str())
    );

    fixture.record_ok(event(
        "r1",
        &source,
        130,
        "r1-regression-a",
        Action::Regression {
            case: "case-a".into(),
        },
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.releases["r1"].review, None);
    assert_eq!(state.releases["r1"].approval_sha256, None);
    assert_eq!(
        state.releases["r1"]
            .open_regressions
            .get("case-a")
            .map(String::as_str),
        Some(pin("r1-regression-a").as_str())
    );

    let before = fixture.history_head.clone();
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                130,
                "r1-deploy-blocked",
                Action::Deployed
            ))
            .unwrap_err()
            .to_string()
            .contains("deployment needs")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                130,
                "r1-regression-dup",
                Action::Regression {
                    case: "case-a".into()
                },
            ))
            .unwrap_err()
            .to_string()
            .contains("already open")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                130,
                "r1-review-open-regression",
                reviewed(AssessmentOutcome::EligibleForReview),
            ))
            .unwrap_err()
            .to_string()
            .contains("outstanding regressions")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event(
        "r1",
        &source,
        140,
        "r1-review-refuted",
        reviewed(AssessmentOutcome::Refuted),
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(
        state.releases["r1"].review,
        Some(AssessmentOutcome::Refuted)
    );
    assert_eq!(state.releases["r1"].approval_sha256, None);
    assert!(state.releases["r1"].open_regressions.contains_key("case-a"));

    fixture.record_ok(event(
        "r1",
        &source,
        150,
        "r1-resolution",
        Action::Resolved {
            case: "case-a".into(),
        },
    ));
    let state = fixture.inspect().production.unwrap();
    assert!(state.releases["r1"].open_regressions.is_empty());
    assert_eq!(state.releases["r1"].review, None);
    assert_eq!(state.releases["r1"].approval_sha256, None);

    let before = fixture.history_head.clone();
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                150,
                "r1-approve-after-resolve",
                Action::Approved,
            ))
            .unwrap_err()
            .to_string()
            .contains("approval requires")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                150,
                "r1-deploy-after-resolve",
                Action::Deployed,
            ))
            .unwrap_err()
            .to_string()
            .contains("deployment needs")
    );
    assert!(
        fixture
            .try_record(event(
                "r1",
                &source,
                150,
                "r1-resolve-unknown",
                Action::Resolved {
                    case: "missing".into()
                },
            ))
            .unwrap_err()
            .to_string()
            .contains("no such open case")
    );
    assert_eq!(fixture.history_head, before);

    fixture.record_ok(event(
        "r1",
        &source,
        160,
        "r1-review-again",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    fixture.record_ok(event(
        "r1",
        &source,
        170,
        "r1-approval-again",
        Action::Approved,
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(
        state.releases["r1"].approval_sha256.as_deref(),
        Some(pin("r1-approval-again").as_str())
    );
    fixture.record_ok(event(
        "r1",
        &source,
        180,
        "r1-deploy-final",
        Action::Deployed,
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.active.as_deref(), Some("r1"));
}
