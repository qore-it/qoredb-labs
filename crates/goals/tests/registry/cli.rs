use qoredb_goals::{
    AssessmentOutcome,
    registry::{Action, EMPTY, Event},
};
use serde_json::Value;

use crate::support::{Fixture, INSTALLATION, built, command, event, pin, rev, reviewed};

fn record_cli(
    fixture: &Fixture,
    head: &str,
    evidence_tag: &str,
    event: Event,
    name: &str,
) -> Value {
    let evidence = fixture.evidence_file(&format!("{name}.evidence"), evidence_tag);
    let (event_path, event_sha) = fixture.event_file(&format!("{name}.event"), &event);
    let output = command(&[
        "record-release",
        "--registry",
        fixture.registry.to_str().unwrap(),
        "--history",
        fixture.history.to_str().unwrap(),
        "--head",
        head,
        "--event",
        event_path.to_str().unwrap(),
        "--sha256",
        &event_sha,
        "--evidence",
        evidence.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    let receipt: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["schema"], "qoredb/production-receipt/v1");
    assert_eq!(receipt["event_sha256"], event_sha);
    assert_eq!(receipt["record_only"], true);
    assert_eq!(receipt["deployment_authorized"], false);
    assert_eq!(receipt["head"].as_str().unwrap().len(), 64);
    receipt
}

#[test]
fn cli_records_release_lifecycle_and_exposes_read_only_receipts() {
    let mut fixture = Fixture::new();
    let source_pin = fixture.register_source("labs", &rev('a'), "cli-src");
    let registry = fixture.registry.to_str().unwrap().to_owned();
    let history = fixture.history.to_str().unwrap().to_owned();

    let mut head = EMPTY.to_string();
    for (name, at, evidence_tag, action) in [
        (
            "cli-r1-build",
            100,
            "cli-r1-build-evidence",
            built(&rev('a'), "cli-r1-binary"),
        ),
        (
            "cli-r1-review",
            110,
            "cli-r1-review-evidence",
            reviewed(AssessmentOutcome::EligibleForReview),
        ),
        (
            "cli-r1-approval",
            120,
            "cli-r1-approval-evidence",
            Action::Approved,
        ),
        (
            "cli-r1-deploy",
            130,
            "cli-r1-deploy-evidence",
            Action::Deployed,
        ),
    ] {
        let receipt = record_cli(
            &fixture,
            &head,
            evidence_tag,
            event("r1", &source_pin, at, evidence_tag, action),
            name,
        );
        head = receipt["head"].as_str().unwrap().to_owned();
    }
    let output = command(&["release-registry", "--registry", &registry, "--json"]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["schema"], "qoredb-labs/registry-view/v1");
    assert_eq!(view["deployment_authorized"], false);
    assert_eq!(view["sources"]["total"], 1);
    assert_eq!(view["sources"]["head"], source_pin);
    assert_eq!(view["sources"]["entries"][0]["sha256"], source_pin);
    assert!(view["events"].is_null());
    assert!(view["production"].is_null());

    let output = command(&["release-registry", "--registry", &registry]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Production history not supplied; deployment status unknown."));

    let output = command(&[
        "release-registry",
        "--registry",
        &registry,
        "--history",
        &history,
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["schema"], "qoredb-labs/registry-view/v1");
    assert_eq!(view["deployment_authorized"], false);
    assert_eq!(view["sources"]["total"], 1);
    assert_eq!(view["events"]["total"], 4);
    assert_eq!(view["events"]["head"], head);
    assert_eq!(
        view["events"]["entries"][3]["item"]["action"]["kind"],
        "deployed"
    );
    assert_eq!(view["production"]["installation"], INSTALLATION);
    assert_eq!(view["production"]["active"], "r1");
    assert_eq!(view["production"]["releases"]["r1"]["source_name"], "labs");
    assert_eq!(
        view["production"]["releases"]["r1"]["source_sha256"],
        source_pin
    );
    assert_eq!(
        view["production"]["releases"]["r1"]["review"],
        "eligible_for_review"
    );
    assert_eq!(
        view["production"]["releases"]["r1"]["approval_sha256"],
        pin("cli-r1-approval-evidence")
    );
    assert_eq!(view["production"]["releases"]["r1"]["rolled_back"], false);

    let output = command(&[
        "release-registry",
        "--registry",
        &registry,
        "--history",
        &history,
    ]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("recorded events"));
    assert!(text.contains("Reported active: r1"));
    assert!(text.contains("approval recorded: true"));

    let evidence = fixture.evidence_file("cli-r2-build.evidence", "cli-r2-build-evidence");
    let (event_path, event_sha) = fixture.event_file(
        "cli-r2-build.event",
        &event(
            "r2",
            &source_pin,
            140,
            "cli-r2-build-evidence",
            built(&rev('b'), "cli-r2-binary"),
        ),
    );
    let output = command(&[
        "record-release",
        "--registry",
        &registry,
        "--history",
        &history,
        "--head",
        &head,
        "--event",
        event_path.to_str().unwrap(),
        "--sha256",
        &event_sha,
        "--evidence",
        evidence.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Recorded production metadata only"));
    let new_head = text.split_whitespace().last().unwrap();
    assert_eq!(new_head.len(), 64);

    let output = command(&[
        "release-registry",
        "--registry",
        &registry,
        "--history",
        &history,
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["events"]["total"], 5);
    assert_eq!(view["events"]["head"], new_head);
    assert_eq!(view["production"]["active"], "r1");
    assert_eq!(view["production"]["releases"]["r2"]["source_name"], "labs");
}

#[test]
fn cli_release_registry_filters_with_since_and_since_event() {
    let mut fixture = Fixture::new();
    let source_one = fixture.register_source("labs", &rev('a'), "cli-inc-one");
    let source_two = fixture.register_source("labs-next", &rev('b'), "cli-inc-two");
    let source_three = fixture.register_source("labs-third", &rev('c'), "cli-inc-three");
    fixture.record_ok(event(
        "r1",
        &source_one,
        100,
        "cli-inc-build",
        built(&rev('a'), "cli-inc-binary"),
    ));
    fixture.record_ok(event(
        "r1",
        &source_one,
        110,
        "cli-inc-review",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    fixture.record_ok(event(
        "r1",
        &source_one,
        120,
        "cli-inc-approval",
        Action::Approved,
    ));
    let snapshot = fixture.inspect();
    let event_pins: Vec<String> = snapshot
        .events
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.sha256.clone())
        .collect();
    let registry = fixture.registry.to_str().unwrap();
    let history = fixture.history.to_str().unwrap();

    let output = command(&[
        "release-registry",
        "--registry",
        registry,
        "--history",
        history,
        "--since",
        &source_one,
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["sources"]["total"], 3);
    assert_eq!(view["sources"]["head"], fixture.source_head);
    assert_eq!(view["sources"]["entries"].as_array().unwrap().len(), 2);
    assert_eq!(view["sources"]["entries"][0]["sequence"], 2);
    assert_eq!(view["sources"]["entries"][1]["sequence"], 3);
    assert_eq!(view["sources"]["entries"][0]["sha256"], source_two);
    assert_eq!(view["events"]["total"], 3);
    assert_eq!(view["events"]["entries"].as_array().unwrap().len(), 3);
    assert_eq!(
        view["production"]["releases"]["r1"]["approval_sha256"],
        pin("cli-inc-approval")
    );
    assert_eq!(view["deployment_authorized"], false);

    let output = command(&[
        "release-registry",
        "--registry",
        registry,
        "--since",
        &source_three,
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["sources"]["total"], 3);
    assert_eq!(view["sources"]["head"], fixture.source_head);
    assert!(view["sources"]["entries"].as_array().unwrap().is_empty());
    assert!(view["events"].is_null());
    assert!(view["production"].is_null());

    let output = command(&[
        "release-registry",
        "--registry",
        registry,
        "--since",
        EMPTY,
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["sources"]["entries"].as_array().unwrap().len(), 3);

    let output = command(&[
        "release-registry",
        "--registry",
        registry,
        "--history",
        history,
        "--since-event",
        &event_pins[0],
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["events"]["total"], 3);
    assert_eq!(view["events"]["head"], fixture.history_head);
    assert_eq!(view["events"]["entries"].as_array().unwrap().len(), 2);
    assert_eq!(view["events"]["entries"][0]["sequence"], 2);
    assert_eq!(view["events"]["entries"][1]["sequence"], 3);
    assert_eq!(view["sources"]["entries"].as_array().unwrap().len(), 3);
    assert_eq!(
        view["production"]["releases"]["r1"]["approval_sha256"],
        pin("cli-inc-approval")
    );

    let output = command(&[
        "release-registry",
        "--registry",
        registry,
        "--history",
        history,
        "--since-event",
        &event_pins[2],
        "--json",
    ]);
    assert!(output.status.success());
    let view: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(view["events"]["total"], 3);
    assert_eq!(view["events"]["head"], fixture.history_head);
    assert!(view["events"]["entries"].as_array().unwrap().is_empty());

    let missing_source = pin("missing-source");
    let missing_event = pin("missing-event");
    for (extra, expected) in [
        (vec!["--since", missing_source.as_str()], "not a prefix"),
        (
            vec!["--history", history, "--since", event_pins[0].as_str()],
            "not a prefix",
        ),
        (
            vec!["--history", history, "--since-event", source_one.as_str()],
            "not a prefix",
        ),
        (
            vec![
                "--history",
                history,
                "--since-event",
                missing_event.as_str(),
            ],
            "not a prefix",
        ),
        (
            vec!["--since-event", EMPTY],
            "--since-event requires --history",
        ),
        (vec!["--history", history, "--since-event", EMPTY], ""),
    ] {
        let mut args = vec!["release-registry", "--registry", registry, "--json"];
        args.extend(extra.iter().copied());
        let output = command(&args);
        if expected.is_empty() {
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let view: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(view["events"]["entries"].as_array().unwrap().len(), 3);
        } else {
            assert_eq!(output.status.code(), Some(1));
            assert!(output.stdout.is_empty());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(expected), "{extra:?}: {stderr}");
        }
    }
}
