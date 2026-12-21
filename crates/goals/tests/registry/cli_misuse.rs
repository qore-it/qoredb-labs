use std::process::Output;

use qoredb_goals::{
    AssessmentOutcome,
    canonical::sha256_hex,
    registry::{Action, EMPTY},
};
use serde_json::{Value, json};

use crate::support::{Fixture, built, command, entry_names, event, pin, rev, reviewed};

fn assert_failure(output: &Output, code: i32, needle: &str) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(needle), "expected {needle:?} in: {stderr}");
}

fn run_record(
    registry: &str,
    history: &str,
    head: &str,
    event_file: &str,
    sha: &str,
    evidence: &str,
) -> Output {
    command(&[
        "record-release",
        "--registry",
        registry,
        "--history",
        history,
        "--head",
        head,
        "--event",
        event_file,
        "--sha256",
        sha,
        "--evidence",
        evidence,
        "--json",
    ])
}

fn replace_flag(args: &mut [String], flag: &str, value: &str) {
    let index = args
        .iter()
        .position(|argument| argument == flag)
        .expect("flag exists");
    args[index + 1] = value.to_owned();
}

#[test]
fn cli_record_release_rejects_digest_and_input_errors_without_artifacts() {
    let mut fixture = Fixture::new();
    let source_pin = fixture.register_source("labs", &rev('a'), "cli-mismatch-src");
    let registry = fixture.registry.to_str().unwrap().to_owned();
    let history = fixture.history.to_str().unwrap().to_owned();
    let build_event = event(
        "r1",
        &source_pin,
        100,
        "cli-mismatch-evidence",
        built(&rev('a'), "cli-mismatch-binary"),
    );
    let evidence = fixture.evidence_file("mismatch.evidence", "cli-mismatch-evidence");
    let (event_file, event_sha) = fixture.event_file("mismatch.event", &build_event);
    let event_path = event_file.to_str().unwrap();
    let evidence_path = evidence.to_str().unwrap();

    for bad_sha in [pin("different-event"), "not-a-sha".into(), "A".repeat(64)] {
        let output = run_record(
            &registry,
            &history,
            EMPTY,
            event_path,
            &bad_sha,
            evidence_path,
        );
        assert_failure(&output, 1, "production event digest changed");
        assert!(!fixture.history.exists());
    }

    let wrong_evidence = fixture.write("mismatch.wrong-evidence", b"wrong evidence");
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        event_path,
        &event_sha,
        wrong_evidence.to_str().unwrap(),
    );
    assert_failure(&output, 1, "missing or mismatched production evidence");
    assert!(!fixture.history.exists());

    let whitespace_tag = "   \n\t";
    let whitespace_event = event(
        "r1",
        &source_pin,
        100,
        whitespace_tag,
        built(&rev('a'), "cli-whitespace-binary"),
    );
    let whitespace_evidence = fixture.evidence_file("mismatch.whitespace-evidence", whitespace_tag);
    let (whitespace_file, whitespace_sha) =
        fixture.event_file("mismatch.whitespace.event", &whitespace_event);
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        whitespace_file.to_str().unwrap(),
        &whitespace_sha,
        whitespace_evidence.to_str().unwrap(),
    );
    assert_failure(&output, 1, "missing or mismatched production evidence");
    assert!(!fixture.history.exists());

    let mut extra_value = serde_json::to_value(&build_event).unwrap();
    extra_value
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), json!(true));
    let extra_raw = serde_json::to_vec_pretty(&extra_value).unwrap();
    let extra_file = fixture.write("mismatch.extra.event", &extra_raw);
    let extra_sha = sha256_hex(&extra_raw);
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        extra_file.to_str().unwrap(),
        &extra_sha,
        evidence_path,
    );
    assert_failure(&output, 1, "field");
    assert!(!fixture.history.exists());

    let mut action_extra_value = serde_json::to_value(&build_event).unwrap();
    action_extra_value["action"]["extra"] = json!(true);
    let action_extra_raw = serde_json::to_vec_pretty(&action_extra_value).unwrap();
    let action_extra_file = fixture.write("mismatch.action-extra.event", &action_extra_raw);
    let action_extra_sha = sha256_hex(&action_extra_raw);
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        action_extra_file.to_str().unwrap(),
        &action_extra_sha,
        evidence_path,
    );
    assert_failure(&output, 1, "unknown field");
    assert!(!fixture.history.exists());

    let approved_extra = event(
        "r1",
        &source_pin,
        100,
        "cli-approved-extra-evidence",
        Action::Approved,
    );
    let mut approved_extra_value = serde_json::to_value(&approved_extra).unwrap();
    approved_extra_value["action"]["extra"] = json!(true);
    let approved_extra_raw = serde_json::to_vec_pretty(&approved_extra_value).unwrap();
    let approved_extra_file = fixture.write("mismatch.approved-extra.event", &approved_extra_raw);
    let approved_extra_sha = sha256_hex(&approved_extra_raw);
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        approved_extra_file.to_str().unwrap(),
        &approved_extra_sha,
        evidence_path,
    );
    assert_failure(&output, 1, "unexpected production event fields");
    assert!(!fixture.history.exists());

    let mut wrong_schema = build_event.clone();
    wrong_schema.schema = "qoredb/production-event/v2".into();
    let (schema_file, schema_sha) = fixture.event_file("mismatch.schema.event", &wrong_schema);
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        schema_file.to_str().unwrap(),
        &schema_sha,
        evidence_path,
    );
    assert_failure(&output, 1, "wrong production event schema");
    assert!(!fixture.history.exists());

    let oversize_bytes = vec![b' '; 64 * 1024 + 1];
    let oversize_file = fixture.write("mismatch.oversize.event", &oversize_bytes);
    let oversize_sha = sha256_hex(&oversize_bytes);
    let output = run_record(
        &registry,
        &history,
        EMPTY,
        oversize_file.to_str().unwrap(),
        &oversize_sha,
        evidence_path,
    );
    assert_failure(&output, 1, "exceeds 65536 bytes");
    assert!(!fixture.history.exists());

    let output = run_record(
        &registry,
        &history,
        EMPTY,
        event_path,
        &event_sha,
        evidence_path,
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(receipt["event_sha256"], event_sha);
    assert_eq!(receipt["record_only"], true);
    assert_eq!(receipt["deployment_authorized"], false);
    assert_eq!(entry_names(&fixture.history), vec!["00000001.json"]);
}

#[test]
fn cli_flag_and_head_misuse_preserves_both_ledgers() {
    let mut fixture = Fixture::new();
    let source_pin = fixture.register_source("labs", &rev('a'), "cli-flags-src");
    fixture.record_ok(event(
        "r1",
        &source_pin,
        100,
        "cli-flags-build",
        built(&rev('a'), "cli-flags-binary"),
    ));
    let registry_before = entry_names(&fixture.registry);
    let history_before = entry_names(&fixture.history);
    let registry = fixture.registry.to_str().unwrap().to_owned();
    let history = fixture.history.to_str().unwrap().to_owned();
    let evidence = fixture.evidence_file("flags.evidence", "cli-flags-review");
    let (event_file, event_sha) = fixture.event_file(
        "flags.event",
        &event(
            "r1",
            &source_pin,
            110,
            "cli-flags-review",
            reviewed(AssessmentOutcome::EligibleForReview),
        ),
    );
    let evidence_path = evidence.to_str().unwrap().to_owned();
    let event_path = event_file.to_str().unwrap().to_owned();
    let full: Vec<String> = [
        "record-release",
        "--registry",
        &registry,
        "--history",
        &history,
        "--head",
        &fixture.history_head,
        "--event",
        &event_path,
        "--sha256",
        &event_sha,
        "--evidence",
        &evidence_path,
        "--json",
    ]
    .into_iter()
    .map(String::from)
    .collect();

    for flag in ["registry", "history", "head", "event", "sha256", "evidence"] {
        let mut args = full.clone();
        let needle = format!("--{flag}");
        let index = args
            .iter()
            .position(|argument| argument == &needle)
            .unwrap();
        args.drain(index..index + 2);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = command(&refs);
        assert_failure(&output, 1, &format!("missing required --{flag}"));
        assert_eq!(entry_names(&fixture.registry), registry_before);
        assert_eq!(entry_names(&fixture.history), history_before);
    }

    let mut unknown = full.clone();
    unknown.push("--extra".into());
    unknown.push("value".into());
    let refs: Vec<&str> = unknown.iter().map(String::as_str).collect();
    assert_failure(&command(&refs), 1, "unexpected flag --extra");
    let output = command(&["release-registry", "--registry", &registry, "--extra", "x"]);
    assert_failure(&output, 1, "unexpected flag --extra");
    let output = command(&["register-source", "--registry", &registry, "--extra", "x"]);
    assert_failure(&output, 1, "unexpected flag --extra");
    let output = command(&["verify-source", "--registry", &registry, "--extra", "x"]);
    assert_failure(&output, 1, "unexpected flag --extra");

    let output = command(&[
        "release-registry",
        "--registry",
        &registry,
        "--registry",
        &registry,
        "--json",
    ]);
    assert_failure(&output, 2, "supplied more than once");
    let output = command(&["release-registry", "--registry"]);
    assert_failure(&output, 2, "requires a value");
    let output = command(&["release-registry", "--registry", "--json"]);
    assert_failure(&output, 2, "requires a value");
    let output = command(&["release-registry", "stray", "--registry", &registry]);
    assert_failure(&output, 2, "unexpected argument stray");
    let output = command(&["definitely-not-a-command"]);
    assert_failure(&output, 1, "unknown command");
    let output = command(&["release-registry", "--json"]);
    assert_failure(&output, 1, "missing required --registry");

    let missing_registry = fixture.root.path().join("missing-registry");
    let output = command(&[
        "release-registry",
        "--registry",
        missing_registry.to_str().unwrap(),
        "--json",
    ]);
    assert_failure(&output, 1, "does not exist");
    let output = command(&[
        "release-registry",
        "--registry",
        &registry,
        "--since-event",
        EMPTY,
        "--json",
    ]);
    assert_failure(&output, 1, "--since-event requires --history");
    let missing_since = pin("flag-missing-since");
    let output = command(&[
        "release-registry",
        "--registry",
        &registry,
        "--since",
        &missing_since,
        "--json",
    ]);
    assert_failure(&output, 1, "not a prefix");

    let output = command(&["register-source", "--registry", &registry, "--json"]);
    assert_failure(&output, 1, "missing required --repo");
    let repo = fixture.root.path().to_str().unwrap();
    let output = command(&[
        "verify-source",
        "--registry",
        &registry,
        "--repo",
        repo,
        "--json",
    ]);
    assert_failure(&output, 1, "missing required --sha256");
    let output = command(&[
        "verify-source",
        "--registry",
        &registry,
        "--repo",
        repo,
        "--sha256",
        "bad-pin",
        "--json",
    ]);
    assert_failure(&output, 1, "invalid source pin");
    let unknown_pin = pin("verify-missing");
    let output = command(&[
        "verify-source",
        "--registry",
        &registry,
        "--repo",
        repo,
        "--sha256",
        &unknown_pin,
        "--json",
    ]);
    assert_failure(&output, 1, "unknown source pin");

    for (head, expected) in [
        (EMPTY.to_string(), "head mismatch"),
        (pin("stale-head"), "head mismatch"),
        ("0".repeat(64), "head mismatch"),
        ("A".repeat(64), "expected ledger head"),
    ] {
        let mut args = full.clone();
        replace_flag(&mut args, "--head", &head);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = command(&refs);
        assert_failure(&output, 1, expected);
        assert_eq!(entry_names(&fixture.registry), registry_before);
        assert_eq!(entry_names(&fixture.history), history_before);
    }

    let fresh_history = fixture.root.path().join("flag-fresh-history");
    let mut args = full.clone();
    replace_flag(&mut args, "--history", fresh_history.to_str().unwrap());
    replace_flag(&mut args, "--head", &pin("fresh-valid-head"));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = command(&refs);
    assert_failure(&output, 1, "does not exist");
    assert!(!fresh_history.exists());

    let malformed_history = fixture.root.path().join("flag-malformed-history");
    let mut args = full.clone();
    replace_flag(&mut args, "--history", malformed_history.to_str().unwrap());
    replace_flag(&mut args, "--head", &"A".repeat(64));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = command(&refs);
    assert_failure(&output, 1, "expected ledger head");
    assert!(!malformed_history.exists());

    assert_eq!(entry_names(&fixture.registry), registry_before);
    assert_eq!(entry_names(&fixture.history), history_before);
    let snapshot = fixture.inspect();
    assert_eq!(snapshot.events.unwrap().total, 1);
    let state = snapshot.production.unwrap();
    assert_eq!(state.releases.len(), 1);
    assert_eq!(state.releases["r1"].review, None);
}
