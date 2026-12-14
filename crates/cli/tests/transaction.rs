mod common;

use common::*;

use std::fs;
use std::path::{Path, PathBuf};

fn write_request(temp: &tempfile::TempDir, name: &str, body: &str) -> PathBuf {
    let path = temp.path().join(name);
    fs::write(&path, body).expect("write request");
    path
}

fn pin_cut(temp: &tempfile::TempDir, root: &str) -> PathBuf {
    let pin = run(&["pin", root]);
    assert_ok(&pin);
    let path = temp.path().join("cut.json");
    fs::write(&path, &pin.stdout).expect("write cut");
    path
}

fn transact(root: &str, input: &Path, cut: &Path) -> std::process::Output {
    run(&["transact", root, path_str(input), "--cut", path_str(cut)])
}

#[test]
fn transact_commits_and_replays_its_outcome() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("base.ndjson");
    write_input(&input, TWO_TRANSACTIONS);
    assert_ok(&run(&["ingest", &root, path_str(&input)]));
    let cut = pin_cut(&temp, &root);

    let body = concat!(
        "{\"request_id\":\"tx-commit\",\"conditions\":[",
        "{\"kind\":\"unchanged\",\"entity\":\"b\"},",
        "{\"kind\":\"version\",\"entity\":\"a\",\"version\":{\"transaction\":2,\"ordinal\":0}},",
        "{\"kind\":\"absent\",\"entity\":\"missing\"},",
        "{\"kind\":\"range\",\"start\":\"a\",\"end\":\"b\"},",
        "{\"kind\":\"empty\",\"start\":\"y\",\"end\":\"z\"},",
        "{\"kind\":\"head\"}],\"mutations\":[",
        "{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"four\"}}]}"
    );
    let request = write_request(&temp, "commit.json", body);

    let first = transact(&root, &request, &cut);
    assert_ok(&first);
    let outcome = stdout_json(&first);
    assert_eq!(outcome["status"], "committed");
    assert_eq!(outcome["request_id"], "tx-commit");
    assert_eq!(outcome["base"], 2);
    assert!(outcome["checked_through"].as_u64().unwrap() >= 2);
    assert!(outcome["sequence"].as_u64().unwrap() > 2);
    assert!(outcome["events"].as_u64().unwrap() >= 1);
    assert!(outcome["conflict"].is_null());
    assert_eq!(
        outcome["store_id"].as_array().map(|bytes| bytes.len()),
        Some(16),
        "store_id is a 16 byte array"
    );

    let lookup = run(&["outcome", &root, "tx-commit"]);
    assert_ok(&lookup);
    assert_eq!(stdout_json(&lookup), outcome);

    let replay = transact(&root, &request, &cut);
    assert_ok(&replay);
    assert_eq!(
        replay.stdout, first.stdout,
        "replay returns the same outcome"
    );

    let missing = run(&["outcome", &root, "never-submitted"]);
    assert_ok(&missing);
    assert!(stdout_json(&missing).is_null());

    let changed = write_request(
        &temp,
        "changed.json",
        concat!(
            "{\"request_id\":\"tx-commit\",\"mutations\":[",
            "{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"five\"}}]}"
        ),
    );
    let reused = transact(&root, &changed, &cut);
    assert_eq!(reused.status.code(), Some(1), "changed inputs reuse an ID");
}

#[test]
fn conflicts_are_reported_and_exit_three() {
    let (temp, root) = initialized_store();
    let first = temp.path().join("first.ndjson");
    write_input(
        &first,
        concat!(
            "{\"request_id\":\"tx-1\",\"mutations\":[",
            "{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}},",
            "{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"two\"}}]}\n"
        ),
    );
    assert_ok(&run(&["ingest", &root, path_str(&first)]));
    let cut = pin_cut(&temp, &root);

    let second = temp.path().join("second.ndjson");
    write_input(
        &second,
        concat!(
            "{\"request_id\":\"tx-2\",\"mutations\":[",
            "{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"three\"}}]}\n"
        ),
    );
    assert_ok(&run(&["ingest", &root, path_str(&second)]));

    let write_conflict = write_request(
        &temp,
        "write-conflict.json",
        concat!(
            "{\"request_id\":\"tx-write\",\"mutations\":[",
            "{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"four\"}}]}"
        ),
    );
    let report = transact(&root, &write_conflict, &cut);
    assert_eq!(report.status.code(), Some(3));
    let outcome = stdout_json(&report);
    assert_eq!(outcome["status"], "conflict");
    assert_eq!(outcome["conflict"]["kind"], "write");
    assert_eq!(outcome["conflict"]["index"], 0);
    assert_eq!(outcome["base"], 1);
    assert!(outcome["sequence"].is_null());
    assert_eq!(stdout_json(&run(&["status", &root]))["head"], 2);

    let replay = transact(&root, &write_conflict, &cut);
    assert_eq!(replay.status.code(), Some(3));
    assert_eq!(replay.stdout, report.stdout);
    let looked_up = run(&["outcome", &root, "tx-write"]);
    assert_ok(&looked_up);
    assert_eq!(stdout_json(&looked_up), outcome);

    let condition_conflict = write_request(
        &temp,
        "condition-conflict.json",
        concat!(
            "{\"request_id\":\"tx-condition\",\"conditions\":[",
            "{\"kind\":\"absent\",\"entity\":\"a\"}]}"
        ),
    );
    let current = pin_cut(&temp, &root);
    let report = transact(&root, &condition_conflict, &current);
    assert_eq!(report.status.code(), Some(3));
    let outcome = stdout_json(&report);
    assert_eq!(outcome["status"], "conflict");
    assert_eq!(outcome["conflict"]["kind"], "condition");
    assert_eq!(outcome["conflict"]["index"], 0);
}

#[test]
fn condition_only_submission_is_read_only() {
    let (temp, root) = initialized_store();
    let input = temp.path().join("base.ndjson");
    write_input(&input, TWO_TRANSACTIONS);
    assert_ok(&run(&["ingest", &root, path_str(&input)]));
    let request = write_request(
        &temp,
        "read-only.json",
        "{\"request_id\":\"tx-read\",\"conditions\":[{\"kind\":\"head\"}]}",
    );

    let output = run(&["transact", &root, path_str(&request), "--at", "2"]);
    assert_ok(&output);
    let outcome = stdout_json(&output);
    assert_eq!(outcome["status"], "read_only");
    assert_eq!(outcome["base"], 2);
    assert!(outcome["sequence"].is_null());
    assert_eq!(outcome["events"], 0);
    assert_eq!(stdout_json(&run(&["status", &root]))["head"], 2);
}

#[test]
fn rejects_bad_usage_and_malformed_documents() {
    let (temp, root) = initialized_store();
    let request = write_request(
        &temp,
        "bad.json",
        "{\"request_id\":\"tx-bad\",\"mutations\":[],\"extra\":1}",
    );
    let no_cut = run(&["transact", &root, path_str(&request)]);
    assert_eq!(no_cut.status.code(), Some(2));
    let both_stdin = run(&["transact", &root, "-", "--cut", "-"]);
    assert_eq!(both_stdin.status.code(), Some(2));

    let unknown = run(&["transact", &root, path_str(&request), "--at", "0"]);
    assert_eq!(unknown.status.code(), Some(1));
    let duplicate = write_request(
        &temp,
        "duplicate.json",
        "{\"request_id\":\"x\",\"request_id\":\"y\",\"mutations\":[]}",
    );
    assert_eq!(
        run(&["transact", &root, path_str(&duplicate), "--at", "0"])
            .status
            .code(),
        Some(1)
    );

    let oversized = temp.path().join("oversized.json");
    fs::write(&oversized, vec![b' '; 8 * 1024 * 1024 + 1]).expect("oversized input");
    let refused = run(&[
        "transact",
        path_str(&temp.path().join("missing-store")),
        path_str(&oversized),
        "--at",
        "0",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("exceeds"));
}
