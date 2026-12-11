mod common;

use common::*;

use std::fs;
use std::io::Write as _;
use std::process::Stdio;
#[test]
fn repeated_request_ids_are_reported_as_replays_not_new_work() {
    let (temp, root) = initialized_store();
    let input_path = temp.path().join("retry.ndjson");
    let line = "{\"request_id\":\"retry-1\",\"mutations\":[{\"entity\":\"r\",\"event_time\":5,\"operation\":{\"kind\":\"put\",\"payload\":\"only-once\"}}]}\n";
    write_input(&input_path, &format!("{line}{line}"));
    let output = run(&["ingest", &root, path_str(&input_path)]);
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["committed"], 1);
    assert_eq!(summary["replayed"], 1);
    assert_eq!(summary["events_committed"], 1);
    assert_eq!(summary["store_consistent"], true);
    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 1);
    assert_eq!(status["head"], 1);
}

#[test]
fn rerunning_input_uses_the_existing_head_watermark_and_limit_accounts_only_new_rows() {
    let (temp, root) = initialized_store();
    let input_path = temp.path().join("replay.ndjson");
    write_input(&input_path, TWO_TRANSACTIONS);

    let first = run(&["ingest", &root, path_str(&input_path)]);
    assert_ok(&first);
    assert_eq!(stdout_json(&first)["head_after"], 2);

    let rerun = run(&["ingest", &root, path_str(&input_path)]);
    assert_ok(&rerun);
    let summary = stdout_json(&rerun);
    assert_eq!(summary["committed"], 0);
    assert_eq!(summary["replayed"], 2);
    assert_eq!(summary["events_committed"], 0);
    assert_eq!(summary["failed"], 0);
    assert_eq!(summary["head_before"], 2);
    assert_eq!(summary["head_after"], 2);
    assert_eq!(summary["store_consistent"], true);
    assert_eq!(summary["input_complete"], true);

    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 3);
    assert_eq!(status["head"], 2);

    let mixed = format!(
        "{}{}\n{}\n",
        TWO_TRANSACTIONS,
        "{\"request_id\":\"tx-3\",\"mutations\":[{\"entity\":\"d\",\"operation\":{\"kind\":\"put\",\"payload\":\"four\"}}]}",
        "{\"request_id\":\"tx-4\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"five\"}}]}"
    );
    write_input(&input_path, &mixed);
    let limited = run(&["ingest", &root, path_str(&input_path), "--limit", "1"]);
    assert_ok(&limited);
    let summary = stdout_json(&limited);
    assert_eq!(summary["committed"], 1);
    assert_eq!(summary["replayed"], 2);
    assert_eq!(summary["events_committed"], 1);
    assert_eq!(summary["head_before"], 2);
    assert_eq!(summary["head_after"], 3);
    assert_eq!(summary["input_complete"], false);
    assert_eq!(summary["store_consistent"], true);

    let resume = run(&["ingest", &root, path_str(&input_path)]);
    assert_ok(&resume);
    let summary = stdout_json(&resume);
    assert_eq!(summary["committed"], 1);
    assert_eq!(summary["replayed"], 3);
    assert_eq!(summary["events_committed"], 1);
    assert_eq!(summary["input_complete"], true);
    assert_eq!(summary["store_consistent"], true);

    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 5);
    assert_eq!(status["head"], 4);
}

#[test]
fn ingest_reports_errors_and_streams_past_oversized_lines() {
    let (_temp, root) = initialized_store();
    let input_path = _temp.path().join("bad.ndjson");
    let long_line = format!(
        "{{\"request_id\":\"long\",\"mutations\":[{{\"entity\":\"c\",\"operation\":{{\"kind\":\"put\",\"payload\":\"{}\"}}}}]}}",
        "x".repeat(500)
    );
    write_input(
        &input_path,
        &format!(
            "{}{}\n{}\n{}",
            TWO_TRANSACTIONS,
            "not json",
            long_line,
            "{\"request_id\":\"tx-3\",\"mutations\":[{\"entity\":\"d\",\"operation\":{\"kind\":\"put\",\"payload\":\"four\"}}]}"
        ),
    );
    let output = run(&[
        "ingest",
        &root,
        path_str(&input_path),
        "--continue-on-error",
        "--max-line-bytes",
        "200",
    ]);
    assert!(
        !output.status.success(),
        "record failures must exit non-zero"
    );
    let summary = stdout_json(&output);
    assert_eq!(summary["committed"], 3);
    assert_eq!(summary["failed"], 2);
    assert_eq!(summary["events_committed"], 4);
    assert_eq!(summary["errors"][0]["line"], 3);
    assert_eq!(summary["errors"][1]["line"], 4);
    assert_eq!(summary["errors_truncated"], false);
    assert_eq!(summary["input_complete"], true);
    assert_eq!(
        summary["streamed_bytes"],
        fs::metadata(&input_path).unwrap().len()
    );

    let feed = stdout_json(&run(&["feed", &root, "--envelope"]));
    let transactions = feed["items"].as_array().unwrap();
    assert_eq!(transactions.len(), 3);
    assert_eq!(transactions[2]["request_id"], "tx-3");
}

#[test]
fn ingest_rejects_a_line_cap_above_the_portable_maximum() {
    let (temp, root) = initialized_store();
    let input_path = temp.path().join("one.ndjson");
    write_input(
        &input_path,
        "{\"request_id\":\"x\",\"mutations\":[{\"entity\":\"k\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n",
    );
    let output = run(&[
        "ingest",
        &root,
        path_str(&input_path),
        "--max-line-bytes",
        "10000000",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("must be 1..="),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 0);
    assert_eq!(status["head"], 0);
}

#[test]
fn read_failure_reports_partial_progress_instead_of_losing_the_summary() {
    let (temp, root) = initialized_store();
    let directory_input = temp.path().join("input-is-a-directory");
    fs::create_dir(&directory_input).unwrap();
    let output = run(&["ingest", &root, path_str(&directory_input)]);
    assert!(
        !output.status.success(),
        "a read failure must exit non-zero"
    );
    let summary = stdout_json(&output);
    assert_eq!(summary["committed"], 0);
    assert_eq!(summary["store_consistent"], true);
    assert_eq!(summary["input_complete"], false);
    assert!(
        summary["stream_error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()),
        "stream_error should be reported: {summary}"
    );
}

#[test]
fn ingest_streams_from_stdin() {
    let (_temp, root) = initialized_store();
    let mut child = qoredb()
        .args(["ingest", &root, "-", "--progress-every", "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn ingest");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(
            b"{\"request_id\":\"stdin-1\",\"mutations\":[{\"entity\":\"s\",\"operation\":{\"kind\":\"put\",\"payload\":\"streamed\"}}]}\n",
        )
        .expect("write stdin");
    let output = child.wait_with_output().expect("ingest output");
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["committed"], 1);
    assert_eq!(summary["request_ids"]["explicit"], 1);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("\"progress\""),
        "progress line should be emitted"
    );
    let point = stdout_json(&run(&["point", &root, "s"]));
    assert_eq!(point["operation"]["payload"], "streamed");
}

#[test]
fn ingest_aborts_on_first_error_by_default() {
    let (_temp, root) = initialized_store();
    let input_path = _temp.path().join("abort.ndjson");
    write_input(
        &input_path,
        &format!(
            "{}{}\n{}",
            TWO_TRANSACTIONS,
            "{\"request_id\":\"broken\"",
            "{\"request_id\":\"tx-9\",\"mutations\":[{\"entity\":\"z\",\"operation\":{\"kind\":\"put\",\"payload\":\"never\"}}]}"
        ),
    );
    let output = run(&["ingest", &root, path_str(&input_path)]);
    assert!(!output.status.success());
    let summary = stdout_json(&output);
    assert_eq!(summary["committed"], 2);
    assert_eq!(summary["failed"], 1);
    assert_eq!(summary["lines"], 3);
    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 3);
}

#[test]
fn ingest_rejects_duplicate_unknown_and_null_fields() {
    let (temp, root) = initialized_store();
    let input_path = temp.path().join("strict.ndjson");
    write_input(
        &input_path,
        concat!(
            "{\"request_id\":\"dup-a\",\"request_id\":\"dup-b\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}]}\n",
            "{\"request_id\":\"null\",\"mutations\":null}\n",
            "{\"request_id\":\"unknown\",\"mutations\":[{\"entity\":\"e\",\"operation\":{\"kind\":\"put\",\"payload\":\"p\"}}],\"extra\":1}\n",
        ),
    );
    let output = run(&[
        "ingest",
        &root,
        path_str(&input_path),
        "--continue-on-error",
    ]);
    assert!(!output.status.success());
    let summary = stdout_json(&output);
    assert_eq!(summary["records"], 3);
    assert_eq!(summary["committed"], 0);
    assert_eq!(summary["failed"], 3);
    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 0);
    assert_eq!(status["head"], 0);
}

#[test]
fn generated_request_ids_are_stable_across_replays() {
    let (_left_temp, left_root) = initialized_store();
    let (_right_temp, right_root) = initialized_store();
    let input_path = _left_temp.path().join("generated.ndjson");
    write_input(
        &input_path,
        "{\"mutations\":[{\"entity\":\"k\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n",
    );
    for root in [&left_root, &right_root] {
        let output = run(&[
            "ingest",
            root,
            path_str(&input_path),
            "--request-id-prefix",
            "import/batch-7",
        ]);
        assert_ok(&output);
        let summary = stdout_json(&output);
        assert_eq!(summary["request_ids"]["generated"], 1);
    }
    let left = stdout_json(&run(&["feed", &left_root, "--envelope"]));
    let right = stdout_json(&run(&["feed", &right_root, "--envelope"]));
    assert_eq!(left["items"][0]["request_id"], "import/batch-7/1");
    assert_eq!(
        left["items"][0]["request_id"],
        right["items"][0]["request_id"]
    );
}
