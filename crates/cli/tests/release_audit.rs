mod common;

use common::*;

use std::collections::BTreeSet;

use serde_json::Value;
use sha2::{Digest, Sha256};

const SCHEMA: &str = "qoredb/release-audit/v1";
const FEED_DOMAIN: &[u8] = b"qoredb/release-audit/feed/v1\0";
const FIELDS: [&str; 13] = [
    "schema",
    "version",
    "binary_sha256",
    "scope",
    "store_id",
    "head",
    "events",
    "logical_payload_bytes",
    "stored_frame_bytes",
    "audit_pages",
    "feed_pages",
    "decoded_bytes",
    "feed_sha256",
];

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn assert_report_shape(value: &Value) {
    let object = value.as_object().expect("report is a JSON object");
    let actual: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    let expected: BTreeSet<&str> = FIELDS.into_iter().collect();
    assert_eq!(actual, expected, "report keys");
    assert!(
        object.values().all(|value| !value.is_object()),
        "report must be flat"
    );
    assert_eq!(object["schema"], SCHEMA);
    assert_eq!(object["version"], env!("CARGO_PKG_VERSION"));
    let executable = std::fs::read(env!("CARGO_BIN_EXE_qoredb")).unwrap();
    assert_eq!(object["binary_sha256"], sha256_hex(&executable));
    assert_eq!(object["scope"], "main");
    let store_id = object["store_id"]
        .as_array()
        .expect("store_id is a 16-byte array");
    assert_eq!(store_id.len(), 16);
    assert!(
        store_id
            .iter()
            .all(|byte| byte.as_u64().is_some_and(|byte| byte <= 255))
    );
    for field in [
        "head",
        "events",
        "logical_payload_bytes",
        "stored_frame_bytes",
        "audit_pages",
        "feed_pages",
        "decoded_bytes",
    ] {
        assert!(object[field].as_u64().is_some(), "{field} is u64");
    }
    let digest = object["feed_sha256"].as_str().expect("feed_sha256 string");
    assert_eq!(digest.len(), 64);
    assert!(
        digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "feed_sha256 must be lowercase hex"
    );
}

#[test]
fn empty_store_reports_zero_totals_and_domain_separated_digest() {
    let (_temp, root) = initialized_store();
    let output = run(&["release-audit", &root]);
    assert_ok(&output);
    let report = stdout_json(&output);
    assert_report_shape(&report);
    assert_eq!(report["head"], 0);
    assert_eq!(report["events"], 0);
    assert_eq!(report["logical_payload_bytes"], 0);
    assert_eq!(report["stored_frame_bytes"], 0);
    assert_eq!(report["audit_pages"], 1);
    assert_eq!(report["feed_pages"], 1);
    assert_eq!(report["decoded_bytes"], 0);
    assert_eq!(report["feed_sha256"], sha256_hex(FEED_DOMAIN));

    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(report["store_id"], status["store_id"]);
}

#[test]
fn multi_page_store_is_deterministic_across_reopen_and_backup_restore() {
    let (temp, root) = initialized_store();
    let mut input = String::new();
    let mut logical = 0u64;
    for index in 1..=130u64 {
        let payload = format!("payload-{index:03}");
        logical += payload.len() as u64;
        input.push_str(&format!(
            "{{\"request_id\":\"tx-{index:03}\",\"mutations\":[{{\"entity\":\"e-{}\",\"event_time\":{index},\"operation\":{{\"kind\":\"put\",\"payload\":\"{payload}\"}}}}]}}\n",
            index % 7
        ));
    }
    let input_path = temp.path().join("multi.ndjson");
    write_input(&input_path, &input);
    let ingest = run(&["ingest", &root, path_str(&input_path)]);
    assert_ok(&ingest);
    assert_eq!(stdout_json(&ingest)["committed"], 130);

    let first = run(&["release-audit", &root]);
    assert_ok(&first);
    assert!(
        !String::from_utf8_lossy(&first.stdout).contains("payload-"),
        "release audit must not print raw payloads"
    );
    let report = stdout_json(&first);
    assert_report_shape(&report);
    assert_eq!(report["head"], 130);
    assert_eq!(report["events"], 130);
    assert_eq!(report["logical_payload_bytes"], logical);
    assert!(
        report["stored_frame_bytes"].as_u64().unwrap() > 0,
        "stored frame bytes are reported"
    );
    assert!(
        report["audit_pages"].as_u64().unwrap() > 1,
        "130 transactions exceed one bounded audit page"
    );
    assert!(
        report["feed_pages"].as_u64().unwrap() > 1,
        "130 transactions exceed one bounded feed page"
    );
    assert!(report["decoded_bytes"].as_u64().unwrap() > 0);

    let reopened = run(&["release-audit", &root]);
    assert_ok(&reopened);
    assert_eq!(stdout_json(&reopened), report, "reopened report is equal");

    let package = temp.path().join("release-package");
    let restored = temp.path().join("release-restored");
    let backup = run(&["backup", &root, path_str(&package)]);
    assert_ok(&backup);
    assert_ok(&run(&["verify", path_str(&package)]));
    let restore = run(&["restore", path_str(&package), path_str(&restored)]);
    assert_ok(&restore);
    let restored_audit = run(&["release-audit", path_str(&restored)]);
    assert_ok(&restored_audit);
    assert_eq!(
        stdout_json(&restored_audit),
        report,
        "backup and restored report is equal"
    );
}

#[test]
fn different_committed_bodies_produce_different_digests() {
    let mut reports = Vec::new();
    for body in ["alpha-body-secret", "beta-body-secret"] {
        let (temp, root) = initialized_store();
        let input_path = temp.path().join("body.ndjson");
        let line = format!(
            "{{\"request_id\":\"same-request\",\"mutations\":[{{\"entity\":\"same-entity\",\"operation\":{{\"kind\":\"put\",\"payload\":\"{body}\"}}}}]}}\n"
        );
        write_input(&input_path, &line);
        assert_ok(&run(&["ingest", &root, path_str(&input_path)]));
        let output = run(&["release-audit", &root]);
        assert_ok(&output);
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains(body),
            "raw body must not be printed"
        );
        let report = stdout_json(&output);
        assert_report_shape(&report);
        assert_eq!(report["head"], 1);
        assert_eq!(report["events"], 1);
        assert_eq!(report["logical_payload_bytes"], body.len() as u64);
        reports.push(report);
    }
    assert_ne!(reports[0]["feed_sha256"], reports[1]["feed_sha256"]);
}

#[test]
fn bad_options_fail_without_stdout_success() {
    let (temp, root) = initialized_store();
    let cases: Vec<Vec<&str>> = vec![
        vec!["release-audit"],
        vec!["release-audit", &root, "--tier-dir", "/tmp/tier"],
        vec!["release-audit", &root, "--tier-pool", "/tmp/pool"],
        vec!["release-audit", &root, "--tier-code", "/tmp/code"],
        vec!["release-audit", &root, "--branch", "main"],
        vec!["release-audit", &root, "--cut", "cut.json"],
        vec!["release-audit", &root, "--at", "0"],
        vec!["release-audit", &root, "--pretty"],
        vec!["release-audit", &root, "--rows", "1"],
        vec!["release-audit", &root, "--after", "0"],
        vec!["release-audit", &root, "extra"],
        vec!["release-audit", &root, "--cache-bytes", "abc"],
        vec!["release-audit", &root, "--cache-bytes"],
        vec![
            "release-audit",
            &root,
            "--cache-bytes",
            "1048576",
            "--cache-bytes",
            "1048576",
        ],
    ];
    for args in cases {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(output.stdout.is_empty(), "args: {args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("error:"),
            "args: {args:?}"
        );
    }

    let missing = temp.path().join("missing-store");
    let output = run(&["release-audit", path_str(&missing)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("error:"));

    let invalid_cache = run(&["release-audit", &root, "--cache-bytes", "0"]);
    assert_eq!(invalid_cache.status.code(), Some(1));
    assert!(invalid_cache.stdout.is_empty());

    let valid_cache = run(&["release-audit", &root, "--cache-bytes", "1048576"]);
    assert_ok(&valid_cache);
    assert_eq!(
        stdout_json(&valid_cache),
        stdout_json(&run(&["release-audit", &root]))
    );
}

#[test]
fn help_documents_usage_without_changing_existing_anchors() {
    let command_help = run(&["release-audit", "--help"]);
    assert_ok(&command_help);
    let text = String::from_utf8_lossy(&command_help.stdout);
    assert!(text.contains("usage: qoredb release-audit ROOT [--cache-bytes N]"));
    assert!(text.contains("qoredb/release-audit/v1"));
    let global = run(&["help"]);
    assert_ok(&global);
    let global_text = String::from_utf8_lossy(&global.stdout);
    assert!(global_text.contains("release-audit"));
    assert!(global_text.contains("audit     Page transaction audit metadata"));
}
