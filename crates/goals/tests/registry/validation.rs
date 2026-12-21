use qoredb_goals::{
    AssessmentOutcome,
    registry::{Action, EMPTY, Proposal, Source},
};

use crate::support::{
    Fixture, api_lookup, api_register, built, entry_names, event, failure, pin, proposal, rev,
    reviewed, source,
};

#[test]
fn source_and_proposal_validation_rejects_bad_identity() {
    let base = source("validation", &rev('a'));
    assert!(base.validate().is_ok());
    for version in ["0.0.0", "1.2.3", "10.20.30"] {
        let mut value = base.clone();
        value.version = version.into();
        assert!(value.validate().is_ok(), "rejected {version}");
    }
    for files in [5, 200_000] {
        let mut value = base.clone();
        value.files = files;
        assert!(value.validate().is_ok(), "rejected {files}");
    }
    for files in [0, 4, 200_001, u64::MAX] {
        let mut value = base.clone();
        value.files = files;
        assert!(value.validate().is_err(), "accepted {files}");
    }
    for version in [
        "",
        "1.2",
        "1.2.3.4",
        "01.2.3",
        "1.02.3",
        "1.2.03",
        "v1.2.3",
        "1.2.3-rc1",
        "1.2.x",
        "1.2.3 ",
        " 1.2.3",
    ] {
        let mut value = base.clone();
        value.version = version.into();
        assert!(value.validate().is_err(), "accepted version {version:?}");
    }
    for revision in [
        String::new(),
        rev('a')[..39].into(),
        "A".repeat(40),
        "0".repeat(40),
        "g".repeat(40),
        "a".repeat(41),
        format!(" {}", rev('a')),
        format!("{} ", rev('a')),
    ] {
        let mut value = base.clone();
        value.revision = revision.clone();
        assert!(value.validate().is_err(), "accepted revision {revision:?}");
    }
    for bad in [
        "0".repeat(64),
        "A".repeat(64),
        base.tree_sha256[..63].to_string(),
        "g".repeat(64),
    ] {
        for slot in 0..4 {
            let mut value = base.clone();
            match slot {
                0 => value.tree_sha256 = bad.clone(),
                1 => value.lock_sha256 = bad.clone(),
                2 => value.manifest_sha256 = bad.clone(),
                _ => value.verification_sha256 = bad.clone(),
            }
            assert!(value.validate().is_err(), "slot {slot} accepted {bad:?}");
        }
    }
    for slot in 1..4 {
        let mut value = base.clone();
        let duplicate = value.tree_sha256.clone();
        match slot {
            1 => value.lock_sha256 = duplicate,
            2 => value.manifest_sha256 = duplicate,
            _ => value.verification_sha256 = duplicate,
        }
        assert!(value.validate().is_err(), "slot {slot} reused digest");
    }

    let round_trip = proposal("labs", &rev('a'), "round-trip");
    let parsed: Proposal =
        serde_json::from_slice(&serde_json::to_vec(&round_trip).unwrap()).unwrap();
    assert_eq!(parsed, round_trip);
    let parsed_source: Source =
        serde_json::from_slice(&serde_json::to_vec(&base).unwrap()).unwrap();
    assert_eq!(parsed_source, base);

    let tmp = tempfile::tempdir().unwrap();
    let invalid = tmp.path().join("invalid-registry");
    let mut bad_names: Vec<String> = ["", ".", "..", "bad name", "bad/name", "bad\nname"]
        .into_iter()
        .map(String::from)
        .collect();
    bad_names.push("naïve".into());
    bad_names.push("x".repeat(121));
    for name in bad_names {
        let error = failure(api_register(
            &invalid,
            EMPTY,
            proposal(&name, &rev('a'), "bad-name-proposal"),
        ))
        .to_string();
        assert!(error.contains("source name"), "{name:?}: {error}");
        assert!(!invalid.exists());
    }
    for (value, expected) in [
        (
            {
                let mut value = proposal("ok", &rev('a'), "bad-version");
                value.source.version = "1.2".into();
                value
            },
            "invalid source version",
        ),
        (
            {
                let mut value = proposal("ok", &rev('a'), "bad-files");
                value.source.files = 4;
                value
            },
            "invalid source inventory size",
        ),
        (
            {
                let mut value = proposal("ok", &rev('a'), "bad-digest");
                value.source.tree_sha256 = "0".repeat(64);
                value
            },
            "invalid or reused source digest",
        ),
        (
            {
                let mut value = proposal("ok", &rev('a'), "bad-commit");
                value.source.revision = "A".repeat(40);
                value
            },
            "nonzero full lowercase commit ID",
        ),
    ] {
        let error = failure(api_register(&invalid, EMPTY, value)).to_string();
        assert!(error.contains(expected), "{expected}: {error}");
        assert!(!invalid.exists());
    }

    let mut fixture = Fixture::new();
    let long_name = "q".repeat(120);
    let first = fixture.register_source(&long_name, &rev('a'), "unique-one");
    assert_eq!(
        api_lookup(&fixture.registry, &first).unwrap().name,
        long_name
    );
    let before = entry_names(&fixture.registry);
    for candidate in [
        proposal(&"Q".repeat(120), &rev('b'), "case-duplicate"),
        proposal("different-name", &rev('a'), "revision-duplicate"),
        proposal(&long_name, &rev('c'), "name-duplicate"),
    ] {
        let error = failure(api_register(&fixture.registry, &first, candidate)).to_string();
        assert!(error.contains("already registered"), "{error}");
        assert_eq!(entry_names(&fixture.registry), before);
    }
}

#[test]
fn events_and_sources_cannot_self_promote_across_projects() {
    let mut fixture = Fixture::new();
    let source_one = fixture.register_source("labs", &rev('a'), "isolated-source");
    let sources_before = entry_names(&fixture.registry);
    fixture.record_ok(event(
        "r1",
        &source_one,
        100,
        "iso-build",
        built(&rev('a'), "iso-binary"),
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(state.releases["r1"].review, None);
    assert_eq!(state.releases["r1"].approval_sha256, None);
    assert_eq!(state.active, None);
    assert_eq!(entry_names(&fixture.registry), sources_before);

    fixture.record_ok(event(
        "r1",
        &source_one,
        110,
        "iso-review",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    let state = fixture.inspect().production.unwrap();
    assert_eq!(
        state.releases["r1"].review,
        Some(AssessmentOutcome::EligibleForReview)
    );
    assert_eq!(state.releases["r1"].approval_sha256, None);

    let head = fixture.history_head.clone();
    let mut self_sourced = event(
        "r1",
        &source_one,
        120,
        "self-sourced",
        built(&rev('b'), "self-binary"),
    );
    self_sourced.evidence_sha256 = source_one.clone();
    let error = fixture.try_record(self_sourced).unwrap_err().to_string();
    assert!(error.contains("bad production evidence pin"), "{error}");
    assert_eq!(fixture.history_head, head);

    let error = fixture
        .try_record(event("r1", &source_one, 120, "iso-build", Action::Approved))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("production evidence already recorded"),
        "{error}"
    );
    assert_eq!(
        fixture.inspect().production.unwrap().releases["r1"].approval_sha256,
        None
    );
    assert_eq!(fixture.history_head, head);

    fixture.record_ok(event(
        "r1",
        &source_one,
        130,
        "iso-approval",
        Action::Approved,
    ));
    let state = fixture.inspect().production.unwrap();
    let approval = state.releases["r1"].approval_sha256.clone().unwrap();
    assert_eq!(approval, pin("iso-approval"));
    assert_ne!(approval, pin("iso-build"));
    assert_ne!(approval, pin("iso-review"));
    assert_eq!(state.releases["r1"].build_evidence_sha256, pin("iso-build"));
    assert_eq!(state.active, None);

    let history_before = fixture.history_head.clone();
    let events_before = fixture.inspect().events.unwrap().total;
    let source_two = fixture.register_source("labs-next", &rev('b'), "second-source");
    assert_ne!(source_two, source_one);
    let snapshot = fixture.inspect();
    assert_eq!(snapshot.sources.total, 2);
    assert_eq!(snapshot.events.unwrap().total, events_before);
    assert_eq!(fixture.history_head, history_before);
    let state = snapshot.production.unwrap();
    assert_eq!(state.releases.len(), 1);
    assert_eq!(state.active, None);
    assert_eq!(
        state.releases["r1"].approval_sha256.as_deref(),
        Some(pin("iso-approval").as_str())
    );
}
