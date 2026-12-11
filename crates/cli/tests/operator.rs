mod common;

use common::*;

use std::fs;
#[test]
fn init_ingest_and_all_operator_reads() {
    let (_temp, root) = initialized_store();
    let input_path = _temp.path().join("input.ndjson");
    write_input(&input_path, TWO_TRANSACTIONS);

    let output = run(&["ingest", &root, path_str(&input_path)]);
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["committed"], 2);
    assert_eq!(summary["failed"], 0);
    assert_eq!(summary["events_committed"], 3);
    assert_eq!(summary["request_ids"]["explicit"], 2);
    assert_eq!(
        summary["streamed_bytes"],
        fs::metadata(&input_path).unwrap().len()
    );
    assert_eq!(summary["input_complete"], true);
    assert_eq!(summary["head_before"], 0);
    assert_eq!(summary["head_after"], 2);
    assert_eq!(summary["store_consistent"], true);
    assert!(summary["fatal"].is_null());
    assert_eq!(summary["uncertain"], false);
    assert!(summary["stream_error"].is_null());

    let status = stdout_json(&run(&["status", &root]));
    assert_eq!(status["events"], 3);
    assert_eq!(status["head"], 2);
    assert!(
        status["store_id"]
            .as_array()
            .is_some_and(|bytes| bytes.len() == 16)
    );
    assert!(
        status["logical_payload_bytes"].as_u64().unwrap_or(0) > 0,
        "logical bytes should be reported"
    );
    assert!(status.get("stored_frame_bytes").is_some());

    let latest = stdout_json(&run(&["point", &root, "a"]));
    assert_eq!(latest["entity"], "a");
    assert_eq!(latest["operation"]["kind"], "put");
    assert_eq!(latest["operation"]["payload"], "three");
    assert_eq!(latest["id"]["transaction"], 2);
    assert_eq!(latest["id"]["ordinal"], 0);

    let oldest = stdout_json(&run(&["point", &root, "a", "--selector", "oldest"]));
    assert_eq!(oldest["operation"]["payload"], "one");

    let exact = stdout_json(&run(&["point", &root, "a", "--selector", "exact:2:0"]));
    assert_eq!(exact["operation"]["payload"], "three");

    let at_time = stdout_json(&run(&["point", &root, "a", "--selector", "event-time:1"]));
    assert_eq!(at_time["operation"]["payload"], "one");

    let missing = stdout_json(&run(&["point", &root, "does-not-exist"]));
    assert!(missing.is_null());

    let pin = stdout_json(&run(&["pin", &root]));
    assert_eq!(pin["sequence"], 2);
    assert_eq!(pin["store_id"], hex_store_id(&status["store_id"]));

    let cut_path = _temp.path().join("cut.json");
    fs::write(&cut_path, serde_json::to_vec(&pin).unwrap()).unwrap();
    let cut_feed = stdout_json(&run(&[
        "feed",
        &root,
        "--cut",
        path_str(&cut_path),
        "--envelope",
    ]));
    assert_eq!(cut_feed["items"].as_array().unwrap().len(), 2);
    let conflict = run(&["feed", &root, "--cut", path_str(&cut_path), "--at", "1"]);
    assert_eq!(conflict.status.code(), Some(2));

    let first_history = stdout_json(&run(&["history", &root, "a", "--rows", "1", "--envelope"]));
    assert_eq!(first_history["items"].as_array().unwrap().len(), 1);
    let next = first_history["next"].clone();
    assert!(!next.is_null(), "a partial page must offer a cursor");
    let second_history = stdout_json(&run(&[
        "history",
        &root,
        "a",
        "--rows",
        "1",
        "--after",
        next.to_string().trim_matches('"'),
        "--envelope",
    ]));
    assert_eq!(second_history["items"].as_array().unwrap().len(), 1);
    assert_eq!(second_history["items"][0]["operation"]["payload"], "three");

    let feed = stdout_json(&run(&["feed", &root, "--envelope"]));
    assert_eq!(feed["items"].as_array().unwrap().len(), 2);
    assert_eq!(feed["items"][0]["request_id"], "tx-1");
    assert_eq!(feed["items"][0]["sequence"], 1);
    assert_eq!(feed["items"][1]["events"].as_array().unwrap().len(), 1);

    let range = stdout_json(&run(&["range", &root, "--envelope"]));
    assert!(
        !range["items"].as_array().unwrap().is_empty(),
        "range should return the live entities"
    );

    let ndjson = run(&["feed", &root]);
    assert_ok(&ndjson);
    assert_eq!(stdout_lines(&ndjson).len(), 2);
}

#[test]
fn audit_pages_transaction_metadata_and_consistency_checks() {
    let (temp, root) = initialized_store();
    let input_path = temp.path().join("audit.ndjson");
    write_input(&input_path, TWO_TRANSACTIONS);
    assert_ok(&run(&["ingest", &root, path_str(&input_path)]));

    let audit = stdout_json(&run(&["audit", &root]));
    assert_eq!(audit["after"], 0);
    assert_eq!(audit["transactions"], 2);
    assert_eq!(audit["events"], 3);
    assert_eq!(audit["logical_payload_bytes"], 11);
    assert!(audit["next"].is_null());
    assert_eq!(audit["cut"]["sequence"], 2);

    let first_page = stdout_json(&run(&["audit", &root, "--rows", "1"]));
    assert_eq!(first_page["transactions"], 1);
    assert_eq!(first_page["events"], 2);
    assert_eq!(first_page["logical_payload_bytes"], 6);
    assert_eq!(first_page["next"], 1);

    let second_page = stdout_json(&run(&["audit", &root, "--rows", "1", "--after", "1"]));
    assert_eq!(second_page["transactions"], 1);
    assert_eq!(second_page["events"], 1);
    assert_eq!(second_page["logical_payload_bytes"], 5);
    assert!(second_page["next"].is_null());
}

#[test]
#[cfg(not(feature = "learned-storage"))]
fn rejects_unknown_storage_model_without_feature() {
    let (_temp, root) = initialized_store();
    let input_path = _temp.path().join("one.ndjson");
    write_input(
        &input_path,
        "{\"request_id\":\"x\",\"mutations\":[{\"entity\":\"k\",\"operation\":{\"kind\":\"put\",\"payload\":\"v\"}}]}\n",
    );
    let output = run(&[
        "ingest",
        &root,
        path_str(&input_path),
        "--storage-model",
        "model.bin",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("learned-storage"),
        "stderr should explain the feature gate: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn init_selects_and_persists_recovery_mode() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("snapshot-store");
    let output = run(&[
        "init",
        path_str(&root),
        "--recovery-mode",
        "allocator-snapshot",
    ]);
    assert_ok(&output);
    let info = stdout_json(&output);
    assert_eq!(info["info"]["recovery_mode"], "allocator_snapshot");
    let status = stdout_json(&run(&["status", path_str(&root)]));
    assert_eq!(status["recovery_mode"], "allocator_snapshot");

    let default_root = temp.path().join("default-store");
    let output = run(&["init", path_str(&default_root)]);
    assert_ok(&output);
    assert_eq!(stdout_json(&output)["info"]["recovery_mode"], "scan");

    let rejected_root = temp.path().join("rejected-store");
    let output = run(&["init", path_str(&rejected_root), "--recovery-mode", "warp"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(!rejected_root.exists());
}

#[test]
fn offline_backup_verify_and_restore_round_trip() {
    let (temp, root) = initialized_store();
    let input_path = temp.path().join("backup.ndjson");
    write_input(&input_path, TWO_TRANSACTIONS);
    assert_ok(&run(&["ingest", &root, path_str(&input_path)]));

    let package = temp.path().join("package");
    let restored = temp.path().join("restored");
    let backup = run(&["backup", &root, path_str(&package)]);
    assert_ok(&backup);
    let report = stdout_json(&backup);
    assert!(!report.is_null());

    let verify = run(&["verify", path_str(&package)]);
    assert_ok(&verify);

    let restore = run(&["restore", path_str(&package), path_str(&restored)]);
    assert_ok(&restore);

    let status = stdout_json(&run(&["status", path_str(&restored)]));
    assert_eq!(status["events"], 3);
    let feed = stdout_json(&run(&["feed", path_str(&restored), "--envelope"]));
    assert_eq!(feed["items"].as_array().unwrap().len(), 2);
}
