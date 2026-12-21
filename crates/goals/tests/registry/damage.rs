use std::{
    fs,
    path::{Path, PathBuf},
};

use qoredb_goals::{
    AssessmentOutcome,
    registry::{Action, EMPTY, Event, Proposal, Source},
};

use crate::support::{
    Fixture, api_inspect, api_lookup, api_record, api_register, built, entry_names, event, failure,
    pin, proposal, rev, reviewed, source as make_source, write_ledger,
};

fn ledger(root: &Path, name: &str, entries: &[Vec<u8>]) -> PathBuf {
    let path = root.join(name);
    write_ledger(&path, entries);
    path
}

fn inspect_error(path: &Path) -> String {
    failure(api_inspect(path, None, None, None)).to_string()
}

fn history_error(registry: &Path, history: &Path) -> String {
    failure(api_inspect(registry, Some(history), None, None)).to_string()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn foreign_schemas_extra_fields_shifted_history_and_wrong_heads_fail() {
    let mut fixture = Fixture::new();
    let source = fixture.register_source("labs", &rev('a'), "src-foreign");
    fixture.record_ok(event(
        "r1",
        &source,
        100,
        "r1-history-build",
        built(&rev('a'), "r1-history-binary"),
    ));
    fixture.record_ok(event(
        "r1",
        &source,
        110,
        "r1-history-review",
        reviewed(AssessmentOutcome::Incomplete),
    ));
    let raw_one = fs::read(fixture.registry.join("00000001.json")).unwrap();
    let raw_history_one = fs::read(fixture.history.join("00000001.json")).unwrap();
    let raw_history_two = fs::read(fixture.history.join("00000002.json")).unwrap();

    let mut proposal_value =
        serde_json::to_value(proposal("labs", &rev('b'), "extra-proposal")).unwrap();
    proposal_value
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), serde_json::json!(true));
    assert!(serde_json::from_value::<Proposal>(proposal_value).is_err());
    let mut source_value = serde_json::to_value(make_source("extra-source", &rev('b'))).unwrap();
    source_value
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), serde_json::json!(true));
    assert!(serde_json::from_value::<Source>(source_value).is_err());
    let mut event_extra =
        serde_json::to_value(event("r1", &source, 120, "extra-event", Action::Approved)).unwrap();
    event_extra
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), serde_json::json!(true));
    assert!(serde_json::from_value::<Event>(event_extra).is_err());
    let extra_top = text(&raw_one).replacen("\"schema\":", "\"extra\": true,\n  \"schema\":", 1);
    let extra_top_dir = ledger(fixture.root.path(), "extra-top", &[extra_top.into_bytes()]);
    assert!(inspect_error(&extra_top_dir).contains("unknown field"));

    let extra_item = text(&raw_one).replace(
        "\"files\": 42",
        "\"files\": 42,\n      \"extra_item\": true",
    );
    let extra_item_dir = ledger(
        fixture.root.path(),
        "extra-item",
        &[extra_item.into_bytes()],
    );
    assert!(inspect_error(&extra_item_dir).contains("unknown field"));

    let foreign_source_schema = text(&raw_one).replace(
        "qoredb-labs/source-registry/v1",
        "qoredb-labs/source-registry/v2",
    );
    assert_ne!(foreign_source_schema, text(&raw_one));
    let foreign_dir = ledger(
        fixture.root.path(),
        "foreign-source",
        &[foreign_source_schema.into_bytes()],
    );
    assert!(inspect_error(&foreign_dir).contains("schema, sequence or predecessor mismatch"));

    let foreign_history_schema = text(&raw_history_one).replace(
        "qoredb/production-history/v1",
        "qoredb/production-history/v2",
    );
    assert_ne!(foreign_history_schema, text(&raw_history_one));
    let foreign_history_dir = ledger(
        fixture.root.path(),
        "foreign-history",
        &[foreign_history_schema.into_bytes()],
    );
    let error = history_error(&fixture.registry, &foreign_history_dir);
    assert!(error.contains("schema, sequence or predecessor mismatch"));

    let foreign_event_schema =
        text(&raw_history_one).replace("qoredb/production-event/v1", "qoredb/production-event/v2");
    assert_ne!(foreign_event_schema, text(&raw_history_one));
    let foreign_event_dir = ledger(
        fixture.root.path(),
        "foreign-event",
        &[foreign_event_schema.into_bytes()],
    );
    let error = history_error(&fixture.registry, &foreign_event_dir);
    assert!(error.contains("wrong production event schema"));

    let shifted = ledger(
        fixture.root.path(),
        "shifted-history",
        std::slice::from_ref(&raw_history_two),
    );
    let error = history_error(&fixture.registry, &shifted);
    assert!(error.contains("schema, sequence or predecessor mismatch"));
    let swapped = ledger(
        fixture.root.path(),
        "swapped-history",
        &[raw_history_two, raw_history_one.clone()],
    );
    let error = history_error(&fixture.registry, &swapped);
    assert!(error.contains("schema, sequence or predecessor mismatch"));

    let mut other = Fixture::new();
    let other_source = other.register_source("labs", &rev('a'), "src-foreign-shifted");
    assert_ne!(other_source, source);
    write_ledger(
        &other.history,
        &[
            raw_history_one,
            fs::read(fixture.history.join("00000002.json")).unwrap(),
        ],
    );
    let error = history_error(&other.registry, &other.history);
    assert!(error.contains("production references unknown source"));
    assert_eq!(entry_names(&other.history).len(), 2);

    let fresh_registry = fixture.root.path().join("fresh-registry");
    let fresh_proposal = proposal("freshest", &rev('c'), "fresh-src");
    for bad in [
        String::new(),
        "not-a-digest".into(),
        "EMPTY".into(),
        "A".repeat(64),
    ] {
        let error =
            failure(api_register(&fresh_registry, &bad, fresh_proposal.clone())).to_string();
        assert!(error.contains("expected ledger head"), "{bad:?}: {error}");
        assert!(!fresh_registry.exists());
    }
    let error = failure(api_register(
        &fresh_registry,
        &pin("wrong-fresh-head"),
        fresh_proposal.clone(),
    ))
    .to_string();
    assert!(error.contains("does not exist"), "{error}");
    assert!(!fresh_registry.exists());

    let fresh_head = api_register(&fresh_registry, EMPTY, fresh_proposal.clone()).unwrap();
    assert_eq!(
        api_lookup(&fresh_registry, &fresh_head).unwrap(),
        fresh_proposal
    );
    let before = entry_names(&fresh_registry);
    for (head, expected) in [
        (EMPTY.to_string(), "head mismatch"),
        ("0".repeat(64), "head mismatch"),
        (pin("stale-source-head"), "head mismatch"),
        ("A".repeat(64), "expected ledger head"),
    ] {
        let error = failure(api_register(
            &fresh_registry,
            &head,
            proposal("another", &rev('d'), "another-src"),
        ))
        .to_string();
        assert!(error.contains(expected), "{head}: {error}");
        assert_eq!(entry_names(&fresh_registry), before);
    }

    let rejected_history = fixture.root.path().join("rejected-history");
    let error = failure(api_record(
        &fixture.registry,
        &rejected_history,
        EMPTY,
        event("ghost", &source, 100, "ghost-record", Action::Approved),
    ));
    assert_eq!(error.to_string(), "no build for this release");
    assert!(!rejected_history.exists());

    let fresh_history = fixture.root.path().join("fresh-history");
    let bad_history_event = event(
        "r1",
        &source,
        100,
        "fresh-history-build",
        built(&rev('a'), "fresh-history-binary"),
    );
    for (head, expected) in [
        ("A".repeat(64), "expected ledger head"),
        (pin("fresh-history-sha"), "does not exist"),
    ] {
        let error = failure(api_record(
            &fixture.registry,
            &fresh_history,
            &head,
            bad_history_event.clone(),
        ))
        .to_string();
        assert!(error.contains(expected), "{error}");
        assert!(!fresh_history.exists());
    }
    let first_head = api_record(
        &fixture.registry,
        &fresh_history,
        EMPTY,
        bad_history_event.clone(),
    )
    .unwrap();
    assert_eq!(entry_names(&fresh_history), vec!["00000001.json"]);
    for (head, expected) in [
        (EMPTY.to_string(), "head mismatch"),
        (pin("stale-history-head"), "head mismatch"),
        ("A".repeat(64), "expected ledger head"),
    ] {
        let error = failure(api_record(
            &fixture.registry,
            &fresh_history,
            &head,
            event(
                "r1",
                &source,
                110,
                "fresh-history-review",
                reviewed(AssessmentOutcome::EligibleForReview),
            ),
        ))
        .to_string();
        assert!(error.contains(expected), "{head}: {error}");
        assert_eq!(entry_names(&fresh_history), vec!["00000001.json"]);
    }
    let second_head = api_record(
        &fixture.registry,
        &fresh_history,
        &first_head,
        event(
            "r1",
            &source,
            110,
            "fresh-history-review",
            reviewed(AssessmentOutcome::EligibleForReview),
        ),
    )
    .unwrap();
    assert_eq!(entry_names(&fresh_history).len(), 2);
    assert_ne!(first_head, second_head);
}

#[test]
fn production_history_must_be_disjoint_from_source_registry() {
    let mut fixture = Fixture::new();
    let source_pin = fixture.register_source("labs", &rev('a'), "src-disjoint");
    let build_event = |at| {
        event(
            "r1",
            &source_pin,
            at,
            "disjoint-build",
            built(&rev('a'), "disjoint-binary"),
        )
    };
    let before = entry_names(&fixture.registry);

    let nested = fixture.registry.join("nested-history");
    let error = failure(api_record(
        &fixture.registry,
        &nested,
        EMPTY,
        build_event(100),
    ))
    .to_string();
    assert!(error.contains("must be disjoint"), "{error}");
    assert!(!nested.exists());
    assert_eq!(entry_names(&fixture.registry), before);

    let error = failure(api_record(
        &fixture.registry,
        &fixture.registry,
        EMPTY,
        build_event(100),
    ))
    .to_string();
    assert!(error.contains("must be disjoint"), "{error}");
    assert_eq!(entry_names(&fixture.registry), before);

    let root = tempfile::tempdir().unwrap();
    let history = root.path().join("history");
    let registry_inside = history.join("registry");
    fs::create_dir_all(&registry_inside).unwrap();
    let inside_pin = api_register(
        &registry_inside,
        EMPTY,
        proposal("labs", &rev('a'), "src-inside"),
    )
    .unwrap();
    let inner_event = event(
        "r1",
        &inside_pin,
        100,
        "inside-build",
        built(&rev('a'), "inside-binary"),
    );
    let error = failure(api_record(&registry_inside, &history, EMPTY, inner_event)).to_string();
    assert!(error.contains("must be disjoint"), "{error}");
    assert_eq!(entry_names(&history), vec!["registry"]);
}
