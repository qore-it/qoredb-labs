use super::*;
use registry::Source;

#[test]
fn a_known_manifest_and_review_must_match_the_recorded_release() {
    let tmp = tempfile::tempdir().unwrap();
    let registry = tmp.path().join("sources");
    let history = tmp.path().join("owner");
    let source = Source {
        revision: "a".repeat(40),
        version: "1.2.3".into(),
        tree_sha256: "1".repeat(64),
        manifest_sha256: "2".repeat(64),
        lock_sha256: "3".repeat(64),
        verification_sha256: "4".repeat(64),
        files: 123,
    };
    let pin = registry::register(
        &registry,
        "empty",
        Proposal {
            name: "test".into(),
            source: source.clone(),
        },
    )
    .unwrap();
    let binary = "5".repeat(64);
    let mut doc = json!({
        "schema":MANIFEST,"profile":PROFILE,"source_sha256":pin,"source":source,
        "revision":source.revision,"source_name":"test","version":source.version,
        "release_id":"rc.1","binary_sha256":binary,"binary_bytes":64,"binary_included":false,
        "deployment_authorized":false,"qualification_evidence":false,"production_approved":false,
        "files":{"REVIEW.md":{}},"store":{"passed":true},"performance":{"passed":true}
    });
    let mut event = Event {
        schema: "qoredb/production-event/v1".into(),
        installation: "staging".into(),
        release: "rc.1".into(),
        at_unix_seconds: 1,
        source_sha256: pin,
        evidence_sha256: sha256_hex(&serde_json::to_vec(&doc).unwrap()),
        action: Action::Built {
            production_revision: "b".repeat(40),
            binary_sha256: binary.clone(),
        },
    };
    let check = |e: &Event, value: &Value, prev: &str| {
        validate(
            e,
            &serde_json::to_vec(value).unwrap(),
            &registry,
            &history,
            prev,
        )
    };
    assert_eq!(check(&event, &doc, "empty").unwrap(), "manifest_binding");
    for (field, wrong) in [
        ("schema", json!("qoredb-goals/release-bundle/v1")),
        ("binary_sha256", json!("0".repeat(64))),
        ("source_sha256", json!("6".repeat(64))),
        ("production_approved", json!(true)),
        ("release_id", json!("rc.2")),
        ("binary_included", json!(true)),
    ] {
        let mut other = doc.clone();
        other[field] = wrong;
        assert!(check(&event, &other, "empty").is_err(), "{field}");
    }
    let head = registry::record(&registry, &history, "empty", event.clone()).unwrap();
    event.action = Action::Reviewed {
        outcome: AssessmentOutcome::Incomplete,
    };
    assert!(check(&event, &doc, &head).is_err());
    doc["schema"] = json!(REVIEW);
    doc["candidate"] = json!("rc.1");
    doc["verified_bundle"] = json!(true);
    doc["manifest_sha256"] = json!(event.evidence_sha256);
    doc["eligible_for_owner_review"] = json!(false);
    doc["review"] = json!({"outcome":"incomplete","blockers":["no drill"]});
    assert_eq!(check(&event, &doc, &head).unwrap(), "review_binding");
    assert!(check(&event, &doc, "empty").is_err());
    event.action = Action::Reviewed {
        outcome: AssessmentOutcome::EligibleForReview,
    };
    assert!(check(&event, &doc, &head).is_err());
    doc["eligible_for_owner_review"] = json!(true);
    doc["review"] = json!({"outcome":"eligible_for_review","blockers":[]});
    assert!(check(&event, &doc, &head).is_err());
    doc["target_logical_bytes"] = json!(3_000_000_000_000_u64);
    doc["review"]["assessment"] = json!({"outcome":"eligible_for_review"});
    doc["review"]["missing_logical_bytes"] = json!(0);
    doc["drill"] =
        json!({"binary_sha256":binary,"logical_payload_bytes":doc["target_logical_bytes"]});
    doc["evidence_sha256"] = json!("7".repeat(64));
    assert_eq!(check(&event, &doc, &head).unwrap(), "review_binding");
    event.action = Action::Approved;
    assert!(check(&event, &doc, &head).is_err());
    assert!(
        check(
            &event,
            &json!({"schema":"qoredb-labs/source-receipt/v1"}),
            &head
        )
        .is_err()
    );
    assert_eq!(
        check(&event, &json!({"schema":"owner/decision/v1"}), &head).unwrap(),
        "external_pin_only"
    );
}
