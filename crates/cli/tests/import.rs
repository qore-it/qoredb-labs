mod common;
mod import_support;

use common::*;
use import_support::*;

use std::fs;
use std::io::{BufRead, BufReader};
use std::process::Stdio;

use serde_json::{Value, json};

const GEN_ONE: &str =
    "{\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}}]}\n";
const GEN_TWO: &str =
    "{\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"two\"}}]}\n";
const GEN_THREE: &str =
    "{\"mutations\":[{\"entity\":\"c\",\"operation\":{\"kind\":\"put\",\"payload\":\"three\"}}]}\n";

#[test]
fn verified_chunks_commit_generated_ids_and_finish() {
    let fixture = Fixture::new();
    let first = fixture.chunk("c0.ndjson", &format!("{GEN_ONE}{GEN_TWO}"));
    let second = fixture.chunk("c1.ndjson", GEN_THREE);
    fixture.manifest("ns", &[first, second]);

    let output = fixture.import(&["--start"]);
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["verdict"], "complete");
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 3);
    assert_eq!(summary["progress"]["replayed"], 0);
    assert_eq!(summary["progress"]["events_committed"], 3);
    assert_eq!(summary["chunks"]["verified_this_run"], 2);
    assert_eq!(summary["store_consistent"], true);
    assert_eq!(fixture.status()["head"], 3);
    assert_eq!(fixture.status()["events"], 3);
    assert_eq!(feed_ids(&fixture.store), vec!["ns/0/1", "ns/0/2", "ns/1/1"]);

    let cursor = fixture.cursor_json().expect("cursor");
    assert_eq!(cursor["status"], "done");
    assert_eq!(cursor["ack_head"], 3);
    assert_eq!(cursor["ack_events"], 3);
    assert_eq!(cursor["last_request_id"], "ns/1/1");
    assert_eq!(cursor["last_receipt_digest"].as_str().unwrap().len(), 64);
    assert_eq!(cursor["state_checksum"].as_str().unwrap().len(), 64);
    assert_spools_cleaned(&fixture);

    let resumed = fixture.import(&[]);
    assert_ok(&resumed);
    let summary = stdout_json(&resumed);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(summary["chunks"]["verified_this_run"], 0);
}

#[test]
fn limit_checkpoints_then_resume_and_start_replays_without_duplicates() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("one.ndjson", &format!("{GEN_ONE}{GEN_TWO}{GEN_THREE}"));
    fixture.manifest("limit", &[chunk]);

    let first = fixture.import(&["--start", "--limit", "1"]);
    assert_ok(&first);
    let summary = stdout_json(&first);
    assert_eq!(summary["verdict"], "in_progress");
    assert_eq!(summary["done"], false);
    assert_eq!(summary["limited"], true);
    assert_eq!(summary["progress"]["committed"], 1);
    let cursor = summary["cursor_persisted"].clone();
    assert_eq!(cursor["chunk_index"], 0);
    assert_eq!(cursor["physical_line"], 1);
    assert!(cursor["byte_offset"].as_u64().unwrap() > 0);

    let second = fixture.import(&[]);
    assert_ok(&second);
    let summary = stdout_json(&second);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 2);
    assert_eq!(fixture.status()["head"], 3);

    let restart_cursor = fixture.temp.path().join("cursor-fresh");
    let restart = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &restart_cursor,
        &["--start"],
    );
    assert_ok(&restart);
    let summary = stdout_json(&restart);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(summary["progress"]["replayed"], 3);
    assert_eq!(fixture.status()["head"], 3);
    assert_eq!(fixture.status()["events"], 3);
    assert_eq!(
        fixture.cursor_json().expect("original cursor")["status"],
        "done"
    );
}

#[test]
fn lost_ack_window_is_reconciled_and_replayed_without_new_data() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("one.ndjson", &unique_lines(64));
    fixture.manifest("ack", &[chunk]);

    let first = fixture.import(&["--start", "--limit", "1"]);
    assert_ok(&first);
    let early = fixture.checkpoint_bytes();
    let early_json: Value = serde_json::from_slice(&early).unwrap();
    assert_eq!(early_json["ack_head"], 1);

    assert_ok(&fixture.import(&[]));
    assert_eq!(fixture.status()["head"], 64);
    fixture.restore_cursor(&early);

    let resumed = fixture.import(&[]);
    assert_ok(&resumed);
    let summary = stdout_json(&resumed);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(summary["progress"]["replayed"], 63);
    assert_eq!(summary["progress"]["replay_window"], 63);
    assert_eq!(summary["store_consistent"], true);
    assert_eq!(fixture.status()["head"], 64);
    assert_eq!(fixture.status()["events"], 64);
}

#[test]
fn sigkill_after_a_checkpoint_resumes_without_duplicate_data() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("kill.ndjson", &unique_lines(1_040));
    fixture.manifest("kill", &[chunk]);

    let args = vec![
        "import".to_string(),
        fixture.store.to_string_lossy().into_owned(),
        fixture.manifest.to_string_lossy().into_owned(),
        fixture.cursor.to_string_lossy().into_owned(),
        "--start".to_string(),
    ];
    let mut child = command_with_output()
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn import");
    let mut reader = BufReader::new(child.stderr.take().expect("stderr"));
    let mut line = String::new();
    let mut killed = false;
    loop {
        line.clear();
        if reader.read_line(&mut line).expect("read progress") == 0 {
            break;
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        let progress = &value["progress"];
        if progress["phase"] == "checkpoint"
            && progress["physical_line"].as_u64().unwrap_or(0) >= 1024
        {
            child.kill().expect("SIGKILL");
            killed = true;
            break;
        }
    }
    assert!(killed, "child exited before the 1024-line checkpoint");
    let status = child.wait().expect("wait for killed child");
    assert!(!status.success(), "SIGKILL must not report success");

    let cursor = fixture
        .cursor_json()
        .expect("cursor must survive SIGKILL atomically");
    assert!(
        cursor["ack_head"].as_u64().unwrap() >= 1_024,
        "checkpoint must cover the durable prefix: {cursor}"
    );

    // A kill can land inside a backend commit, which the engine's bounded open
    // deliberately refuses. The explicit operator recovery path is allowed;
    // the cursor must still resume without duplicating data.
    let probe = run(&["status", path_str(&fixture.store)]);
    if !probe.status.success() {
        assert_ok(&run(&["recover", path_str(&fixture.store)]));
    }

    let resumed = fixture.import(&[]);
    assert_ok(&resumed);
    let summary = stdout_json(&resumed);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["verdict"], "complete");
    assert_eq!(fixture.status()["head"], 1_040);
    assert_eq!(fixture.status()["events"], 1_040);
    assert_spools_cleaned(&fixture);
}

#[test]
fn a_completed_chunk_source_is_not_read_on_resume() {
    let fixture = Fixture::new();
    let first = fixture.chunk("c0.ndjson", GEN_ONE);
    let second = fixture.chunk("c1.ndjson", &format!("{GEN_TWO}{GEN_THREE}"));
    fixture.manifest("omit", &[first, second]);

    let limited = fixture.import(&["--start", "--limit", "2"]);
    assert_ok(&limited);
    let summary = stdout_json(&limited);
    assert_eq!(summary["progress"]["committed"], 2);
    assert_eq!(summary["cursor_persisted"]["chunk_index"], 1);

    fs::remove_file(fixture.source.join("c0.ndjson")).expect("omit completed chunk");
    let resumed = fixture.import(&[]);
    assert_ok(&resumed);
    let summary = stdout_json(&resumed);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 1);
    assert_eq!(summary["chunks"]["verified_this_run"], 1);
    assert_eq!(fixture.status()["head"], 3);
}

#[test]
fn digest_and_size_mismatches_refuse_before_any_data_write() {
    let fixture = Fixture::new();
    let body = format!("{GEN_ONE}{GEN_TWO}");
    let mut wrong_digest = fixture.chunk("bad.ndjson", &body);
    wrong_digest["sha256"] = json!("0".repeat(64));
    fixture.manifest("digest", &[wrong_digest]);
    let digest_cursor = fixture.temp.path().join("cursor-digest");
    let output = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &digest_cursor,
        &["--start"],
    );
    assert_eq!(output.status.code(), Some(1));
    let summary = stdout_json(&output);
    assert_eq!(summary["error"]["class"], "chunk_digest_mismatch");
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(fixture.status()["head"], 0);
    assert_eq!(fixture.status()["events"], 0);
    assert_no_spools(&digest_cursor);

    let mut wrong_size = fixture.chunk("size.ndjson", &body);
    wrong_size["bytes"] = json!(body.len() + 1);
    fixture.manifest("size", &[wrong_size]);
    let size_cursor = fixture.temp.path().join("cursor-size");
    let output = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &size_cursor,
        &["--start"],
    );
    assert_eq!(output.status.code(), Some(1));
    let summary = stdout_json(&output);
    assert_eq!(summary["error"]["class"], "chunk_size_mismatch");
    assert_eq!(fixture.status()["head"], 0);

    let mut too_small = fixture.chunk("small.ndjson", &body);
    too_small["bytes"] = json!(body.len() - 1);
    fixture.manifest("small", &[too_small]);
    let small_cursor = fixture.temp.path().join("cursor-small");
    let output = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &small_cursor,
        &["--start"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout_json(&output)["error"]["class"],
        "chunk_size_mismatch"
    );
    assert_eq!(fixture.status()["head"], 0);
}

#[test]
fn modified_manifest_and_foreign_store_are_refused() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("one.ndjson", &format!("{GEN_ONE}{GEN_TWO}"));
    fixture.manifest("bind", &[chunk]);
    assert_ok(&fixture.import(&["--start", "--limit", "1"]));

    let original = fs::read(&fixture.manifest).expect("manifest bytes");
    let value: Value = serde_json::from_slice(&original).expect("manifest JSON");
    fs::write(
        &fixture.manifest,
        serde_json::to_vec_pretty(&value).expect("pretty manifest"),
    )
    .expect("rewrite manifest");
    let output = fixture.import(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "manifest_changed");

    fs::write(&fixture.manifest, &original).expect("restore manifest");
    let other = fixture.temp.path().join("other-store");
    assert_ok(&run(&["init", path_str(&other)]));
    let output = run_import_at(&other, &fixture.manifest, &fixture.cursor, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout_json(&output)["error"]["class"],
        "cursor_store_mismatch"
    );
    assert_eq!(fixture.status()["head"], 1);
}

#[test]
fn an_invalid_line_stops_without_skipping() {
    let fixture = Fixture::new();
    let body = format!("{GEN_ONE}not a request\n{GEN_THREE}");
    let chunk = fixture.chunk("mix.ndjson", &body);
    fixture.manifest("mix", &[chunk]);

    let output = fixture.import(&["--start"]);
    assert_eq!(output.status.code(), Some(1));
    let summary = stdout_json(&output);
    assert_eq!(summary["error"]["class"], "invalid_line");
    assert_eq!(summary["progress"]["committed"], 1);
    assert_eq!(fixture.status()["head"], 1);
    assert_eq!(fixture.status()["events"], 1);

    let retry = fixture.import(&[]);
    assert_eq!(retry.status.code(), Some(1));
    assert_eq!(stdout_json(&retry)["error"]["class"], "invalid_line");
    assert_eq!(fixture.status()["head"], 1);
    assert_eq!(fixture.status()["events"], 1);
    assert_eq!(feed_ids(&fixture.store), vec!["mix/0/1"]);
}

#[test]
fn limit_at_a_chunk_end_advances_the_completed_chunk() {
    let fixture = Fixture::new();
    let first = fixture.chunk("c0.ndjson", GEN_ONE);
    let second = fixture.chunk("c1.ndjson", GEN_TWO);
    fixture.manifest("edge", &[first, second]);

    let output = fixture.import(&["--start", "--limit", "1"]);
    assert_ok(&output);
    let summary = stdout_json(&output);
    assert_eq!(summary["progress"]["committed"], 1);
    assert_eq!(summary["done"], false);
    assert_eq!(summary["cursor_persisted"]["chunk_index"], 1);
    assert_eq!(summary["cursor_persisted"]["byte_offset"], 0);

    fs::remove_file(fixture.source.join("c0.ndjson")).expect("omit completed chunk");
    let resumed = fixture.import(&[]);
    assert_ok(&resumed);
    let summary = stdout_json(&resumed);
    assert_eq!(summary["done"], true);
    assert_eq!(summary["progress"]["committed"], 1);
    assert_eq!(fixture.status()["head"], 2);
}

#[test]
fn a_conflicting_explicit_request_id_is_refused() {
    let fixture = Fixture::new();
    let pre = fixture.temp.path().join("pre.ndjson");
    write_input(
        &pre,
        "{\"request_id\":\"dup\",\"mutations\":[{\"entity\":\"z\",\"operation\":{\"kind\":\"put\",\"payload\":\"A\"}}]}\n",
    );
    assert_ok(&run(&["ingest", path_str(&fixture.store), path_str(&pre)]));

    let chunk = fixture.chunk(
        "conflict.ndjson",
        "{\"request_id\":\"dup\",\"mutations\":[{\"entity\":\"z\",\"operation\":{\"kind\":\"put\",\"payload\":\"B\"}}]}\n",
    );
    fixture.manifest("conflict", &[chunk]);
    let output = fixture.import(&["--start"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "request_conflict");
    assert_eq!(fixture.status()["head"], 1);
    assert_eq!(fixture.status()["events"], 1);
    assert_eq!(feed_ids(&fixture.store), vec!["dup"]);
}
