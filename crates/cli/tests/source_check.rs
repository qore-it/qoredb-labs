mod common;

use common::*;

use std::fs;
use std::os::unix::fs::symlink;

use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn output_text(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

const VALID_LINE: &str = "{\"request_id\":\"tx-1\",\"mutations\":[{\"entity\":\"a\",\"event_time\":1,\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}}]}\n";
const SECOND_LINE: &str = "{\"request_id\":\"tx-2\",\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"two\"}}]}\n";

#[test]
fn valid_source_matches_operator_effect_and_hashes_all_bytes() {
    let (temp, root) = initialized_store();
    let path = temp.path().join("valid.ndjson");
    write_input(&path, TWO_TRANSACTIONS);
    let file_bytes = fs::read(&path).unwrap();

    let check = run(&["source-check", path_str(&path), "--max-bytes", "1000000"]);
    assert_ok(&check);
    let summary = stdout_json(&check);
    assert_eq!(summary["verdict"], "shape_valid");
    assert_eq!(summary["frames"]["records"], 2);
    assert_eq!(summary["frames"]["valid"], 2);
    assert_eq!(summary["frames"]["invalid"], 0);
    assert_eq!(summary["frames"]["malformed"], 0);
    assert_eq!(summary["frames"]["oversized"], 0);
    assert_eq!(summary["candidates"]["transactions"], 2);
    assert_eq!(summary["candidates"]["events"], 3);
    assert_eq!(summary["bytes"]["candidate_logical_payload"], 11);
    assert_eq!(summary["bytes"]["read"], file_bytes.len());
    assert_eq!(summary["bytes"]["source"], file_bytes.len());
    assert_eq!(
        summary["sha256"].as_str(),
        Some(sha256_hex(&file_bytes).as_str())
    );
    assert_eq!(summary["sha256_complete"], true);
    assert_eq!(summary["source"]["stable"], true);
    assert_eq!(summary["request_ids"]["explicit"], 2);
    assert_eq!(summary["request_ids"]["generated"], 0);

    let ingest = run(&["ingest", &root, path_str(&path)]);
    assert_ok(&ingest);
    let ingested = stdout_json(&ingest);
    assert_eq!(ingested["committed"], summary["candidates"]["transactions"]);
    assert_eq!(
        ingested["events_committed"],
        summary["candidates"]["events"]
    );
    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(
        status["logical_payload_bytes"],
        summary["bytes"]["candidate_logical_payload"]
    );
}

#[test]
fn byte_cap_is_refused_before_reading_and_exact_cap_is_accepted() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("one.ndjson");
    write_input(&path, VALID_LINE);
    let length = fs::metadata(&path).unwrap().len();
    let length_text = length.to_string();
    let below = (length - 1).to_string();

    let refused = run(&["source-check", path_str(&path), "--max-bytes", &below]);
    assert_eq!(refused.status.code(), Some(1));
    let summary = stdout_json(&refused);
    assert_eq!(summary["verdict"], "refused");
    assert_eq!(summary["refusal"]["class"], "cap_exceeded");
    assert_eq!(summary["bytes"]["read"], 0);
    assert!(summary["sha256"].is_null());
    assert_eq!(summary["sha256_complete"], false);
    assert_eq!(summary["bytes"]["source"], length);

    let accepted = run(&["source-check", path_str(&path), "--max-bytes", &length_text]);
    assert_ok(&accepted);
    assert_eq!(stdout_json(&accepted)["verdict"], "shape_valid");
}

#[test]
fn strict_inputs_are_counted_and_never_echo_values_or_ids() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("strict.ndjson");
    let body = concat!(
        "{\"request_id\":\"dup-a\",\"request_id\":\"dup-b\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
        "{\"request_id\":\"unknown\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}],\"extra\":1}\n",
        "{\"request_id\":null,\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
        "{\"request_id\":\"mystery\",\"mutations\":[{\"entity\":\"e\",\"oops\":1,\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
        "{\"request_id\":\"empty\",\"mutations\":[]}\n",
        "{\"request_id\":\"twice\",\"mutations\":[{\"entity\":\"same\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}},{\"entity\":\"same\",\"operation\":{\"kind\":\"put\",\"payload\":\"q\"}}]}\n",
        "{\"request_id\":\"float\",\"mutations\":[{\"entity\":\"e\",\"event_time\":1.5,\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
        "{\"request_id\":\"SECRET-ID\",\"mutations\":\"SECRET-PAYLOAD\"}\n",
        "{\"request_id\":\"good\",\"mutations\":[{\"entity\":\"good\",\"operation\":{\"kind\":\"put\",\"payload\":\"PRIVATE-PAYLOAD\"}}]}\n",
    );
    write_input(&path, body);

    let output = run(&["source-check", path_str(&path), "--max-bytes", "1000000"]);
    assert_eq!(output.status.code(), Some(1));
    let summary = stdout_json(&output);
    assert_eq!(summary["verdict"], "shape_invalid");
    assert_eq!(summary["frames"]["records"], 9);
    assert_eq!(summary["frames"]["valid"], 1);
    assert_eq!(summary["frames"]["invalid"], 8);
    assert_eq!(summary["frames"]["parse_failures"], 6);
    assert_eq!(summary["frames"]["shape_failures"], 2);
    assert_eq!(summary["frames"]["malformed"], 8);
    assert_eq!(summary["candidates"]["events"], 1);
    assert_eq!(summary["errors_reported"], 8);
    assert_eq!(summary["errors_truncated"], false);
    assert_eq!(summary["sha256_complete"], true);
    assert_eq!(
        summary["sha256"].as_str(),
        Some(sha256_hex(body.as_bytes()).as_str())
    );

    let classes: Vec<&str> = summary["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|error| error["class"].as_str().unwrap())
        .collect();
    assert!(classes.contains(&"invalid_request_id"));
    assert!(classes.contains(&"invalid_schema"));
    assert!(classes.contains(&"invalid_shape"));

    let text = output_text(&output);
    for private in ["SECRET-PAYLOAD", "SECRET-ID", "PRIVATE-PAYLOAD"] {
        assert!(!text.contains(private), "output leaked {private}: {text}");
    }
}

#[test]
fn equal_logical_answers_with_different_bytes_have_different_digests() {
    let temp = tempfile::tempdir().unwrap();
    let compact = temp.path().join("compact.ndjson");
    let spaced = temp.path().join("spaced.ndjson");
    write_input(
        &compact,
        "{\"request_id\":\"same\",\"mutations\":[{\"entity\":\"k\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n",
    );
    write_input(
        &spaced,
        "{ \"mutations\" : [ { \"entity\" : \"k\" , \"operation\" : { \"kind\" : \"put\" , \"payload\" : \"v\" } } ] , \"request_id\" : \"same\" }\n",
    );

    let left = stdout_json(&run(&[
        "source-check",
        path_str(&compact),
        "--max-bytes",
        "1000000",
    ]));
    let right = stdout_json(&run(&[
        "source-check",
        path_str(&spaced),
        "--max-bytes",
        "1000000",
    ]));
    assert_eq!(left["verdict"], "shape_valid");
    assert_eq!(right["verdict"], "shape_valid");
    assert_eq!(left["candidates"], right["candidates"]);
    assert_eq!(left["bytes"]["candidate_logical_payload"], 1);
    assert_ne!(left["bytes"]["read"], right["bytes"]["read"]);
    assert_ne!(left["sha256"], right["sha256"]);
    assert_eq!(left["sha256_complete"], true);
    assert_eq!(right["sha256_complete"], true);
}

#[test]
fn bad_sources_are_refused_without_a_digest() {
    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("directory");
    fs::create_dir(&directory).unwrap();
    let target = temp.path().join("target.ndjson");
    write_input(&target, VALID_LINE);
    let link = temp.path().join("link.ndjson");
    symlink(&target, &link).unwrap();
    let missing = temp.path().join("missing.ndjson");

    for (path, class) in [
        (directory.as_path(), "not_regular_file"),
        (link.as_path(), "symlink_source"),
        (missing.as_path(), "unreadable_source"),
    ] {
        let output = run(&["source-check", path_str(path), "--max-bytes", "1000"]);
        assert_eq!(output.status.code(), Some(1), "path: {path:?}");
        let summary = stdout_json(&output);
        assert_eq!(summary["verdict"], "refused");
        assert_eq!(summary["refusal"]["class"], class);
        assert_eq!(summary["bytes"]["read"], 0);
        assert!(summary["sha256"].is_null());
        assert_eq!(summary["sha256_complete"], false);
    }
}

#[test]
fn blank_oversized_and_bom_frames_are_counted_and_hashed() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("mixed.ndjson");
    let mut body = Vec::new();
    body.extend_from_slice(b"\n");
    body.extend_from_slice(b"   \t\n");
    body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    body.extend_from_slice(VALID_LINE.as_bytes());
    body.extend(std::iter::repeat_n(b'x', 200));
    body.push(b'\n');
    body.extend_from_slice(SECOND_LINE.as_bytes());
    fs::write(&path, &body).unwrap();

    let output = run(&[
        "source-check",
        path_str(&path),
        "--max-bytes",
        "10000",
        "--max-line-bytes",
        "160",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let summary = stdout_json(&output);
    assert_eq!(summary["verdict"], "shape_invalid");
    assert_eq!(summary["frames"]["lines"], 5);
    assert_eq!(summary["frames"]["records"], 3);
    assert_eq!(summary["frames"]["blank"], 2);
    assert_eq!(summary["frames"]["valid"], 2);
    assert_eq!(summary["frames"]["oversized"], 1);
    assert_eq!(summary["frames"]["invalid"], 1);
    assert_eq!(summary["bytes"]["read"], body.len());
    assert_eq!(summary["sha256"].as_str(), Some(sha256_hex(&body).as_str()));
    assert_eq!(summary["sha256_complete"], true);
}

#[test]
fn blank_only_source_is_structurally_qualified() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("blank.ndjson");
    let body = b"\n\n   \n";
    fs::write(&path, body).unwrap();
    let output = run(&["source-check", path_str(&path), "--max-bytes", "100"]);
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["verdict"], "shape_valid");
    assert_eq!(summary["frames"]["records"], 0);
    assert_eq!(summary["frames"]["blank"], 3);
    assert_eq!(summary["bytes"]["read"], body.len());
    assert_eq!(summary["sha256_complete"], true);
}

#[test]
fn generated_ids_follow_the_prefix_without_echoing_ids() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("generated.ndjson");
    write_input(
        &path,
        concat!(
            "{\"mutations\":[{\"entity\":\"k\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n",
            "{\"request_id\":\"explicit-1\",\"mutations\":[{\"entity\":\"k2\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n"
        ),
    );
    let output = run(&[
        "source-check",
        path_str(&path),
        "--max-bytes",
        "1000",
        "--request-id-prefix",
        "import/batch-7",
    ]);
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["frames"]["valid"], 2);
    assert_eq!(summary["frames"]["shape_failures"], 0);
    assert_eq!(summary["frames"]["parse_failures"], 0);
    assert_eq!(summary["request_ids"]["generated"], 1);
    assert_eq!(summary["request_ids"]["explicit"], 1);
    assert!(!output_text(&output).contains("explicit-1"));
    assert!(!output_text(&output).contains("import/batch-7"));
}

#[test]
fn usage_errors_are_rejected_before_touching_the_source() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("one.ndjson");
    write_input(&path, VALID_LINE);

    for args in [
        vec!["source-check", path_str(&path)],
        vec!["source-check", path_str(&path), "--max-bytes", "0"],
        vec![
            "source-check",
            path_str(&path),
            "--max-bytes",
            "1000",
            "--max-line-bytes",
            "10000000",
        ],
        vec!["source-check", "-", "--max-bytes", "1000"],
        vec![
            "source-check",
            path_str(&path),
            "--max-bytes",
            "1000",
            "extra",
        ],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(
            output.stdout.is_empty(),
            "usage errors must not print a summary: {args:?}"
        );
    }
}

#[test]
fn unknown_flags_are_rejected_without_a_summary() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("one.ndjson");
    write_input(&path, VALID_LINE);
    let output = run(&[
        "source-check",
        path_str(&path),
        "--max-bytes",
        "1000",
        "--pretty",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unknown flag --pretty"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
