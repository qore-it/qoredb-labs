mod common;
mod import_support;

use common::*;
use import_support::*;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

use serde_json::json;

const GEN_ONE: &str =
    "{\"mutations\":[{\"entity\":\"a\",\"operation\":{\"kind\":\"put\",\"payload\":\"one\"}}]}\n";
const GEN_TWO: &str =
    "{\"mutations\":[{\"entity\":\"b\",\"operation\":{\"kind\":\"put\",\"payload\":\"two\"}}]}\n";

#[test]
fn manifest_schema_and_caps_are_strict() {
    let fixture = Fixture::new();
    let body = format!("{GEN_ONE}{GEN_TWO}");
    let good = fixture.chunk_without_source("bad.ndjson", &body);

    let cases = vec![
        (
            json!({"schema": "qoredb.import/v2", "namespace": "ns", "chunks": [good.clone()]}),
            "manifest_schema",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns/x", "chunks": [good.clone()]}),
            "manifest_schema",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [good.clone()], "extra": 1}),
            "manifest_schema",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [
                {"file": "../bad.ndjson", "bytes": body.len() as u64, "sha256": sha_hex(body.as_bytes())}
            ]}),
            "manifest_schema",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [
                {"file": "bad.txt", "bytes": body.len() as u64, "sha256": sha_hex(body.as_bytes())}
            ]}),
            "manifest_schema",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [
                {"file": "bad.ndjson", "bytes": body.len() as u64, "sha256": sha_hex(body.as_bytes()).to_uppercase()}
            ]}),
            "chunk_digest_invalid",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [good.clone(), good.clone()]}),
            "manifest_duplicate_file",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [
                {"file": "huge.ndjson", "bytes": 128 * 1024 * 1024 + 1, "sha256": "a".repeat(64)}
            ]}),
            "chunk_too_large",
        ),
        (
            json!({"schema": "qoredb.import/v1", "namespace": "ns", "chunks": [
                {"file": "bad.ndjson", "bytes": body.len() as u64, "sha256": "a".repeat(64), "extra": true}
            ]}),
            "manifest_schema",
        ),
    ];
    for (value, class) in cases {
        fixture.manifest_raw(&value);
        let output = fixture.import(&["--start"]);
        assert_eq!(output.status.code(), Some(1), "case: {value}");
        assert_eq!(
            stdout_json(&output)["error"]["class"],
            class,
            "case: {value}"
        );
    }

    fs::write(
        &fixture.manifest,
        b"{\"schema\":\"qoredb.import/v1\",\"namespace\":\"a\",\"namespace\":\"b\",\"chunks\":[]}",
    )
    .unwrap();
    let output = fixture.import(&["--start"]);
    assert_eq!(stdout_json(&output)["error"]["class"], "manifest_schema");
    assert_eq!(fixture.status()["head"], 0);
}

#[test]
fn symlink_and_fifo_chunks_are_refused() {
    let fixture = Fixture::new();
    let body = format!("{GEN_ONE}{GEN_TWO}");
    let target = fixture.source.join("real.ndjson");
    fs::write(&target, &body).unwrap();
    let link = fixture.source.join("link.ndjson");
    symlink(&target, &link).unwrap();
    fixture.manifest(
        "link",
        &[json!({
            "file": "link.ndjson",
            "bytes": body.len() as u64,
            "sha256": sha_hex(body.as_bytes()),
        })],
    );
    let output = fixture.import(&["--start"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "chunk_unreadable");
    assert_eq!(fixture.status()["head"], 0);

    let fifo = fixture.source.join("pipe.ndjson");
    let status = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
    assert!(status.success());
    fixture.manifest(
        "fifo",
        &[json!({
            "file": "pipe.ndjson",
            "bytes": 0,
            "sha256": sha_hex(b""),
        })],
    );
    let fifo_cursor = fixture.temp.path().join("cursor-fifo");
    let output = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &fifo_cursor,
        &["--start"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "chunk_not_regular");
    assert_eq!(fixture.status()["head"], 0);
}

#[test]
fn cursor_directory_must_be_private_and_outside_the_store() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("one.ndjson", GEN_ONE);
    fixture.manifest("cursor", &[chunk]);

    let inside = fixture.store.join("cursor");
    let output = run_import_at(&fixture.store, &fixture.manifest, &inside, &["--start"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout_json(&output)["error"]["class"],
        "cursor_dir_inside_store"
    );

    let shared = fixture.temp.path().join("shared");
    fs::create_dir(&shared).unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
    let output = run_import_at(&fixture.store, &fixture.manifest, &shared, &["--start"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout_json(&output)["error"]["class"],
        "cursor_dir_not_private"
    );
    assert_eq!(fixture.status()["head"], 0);
}

#[test]
fn missing_cursor_requires_explicit_start_and_missing_chunks_are_refused() {
    let fixture = Fixture::new();
    let body = format!("{GEN_ONE}{GEN_TWO}");
    let chunk = fixture.chunk("one.ndjson", &body);
    fixture.manifest("missing", &[chunk]);

    let output = fixture.import(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "missing_cursor");
    assert_eq!(fixture.status()["head"], 0);

    fs::remove_file(fixture.source.join("one.ndjson")).unwrap();
    let output = fixture.import(&["--start"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "chunk_unreadable");
    assert_eq!(fixture.status()["head"], 0);
}

#[test]
fn parseable_cursor_tampering_is_refused_by_the_state_checksum() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("one.ndjson", &format!("{GEN_ONE}{GEN_TWO}"));
    fixture.manifest("tamper", &[chunk]);
    assert_ok(&fixture.import(&["--start"]));

    let mut cursor = fixture.cursor_json().expect("cursor");
    let events = cursor["ack_events"].as_u64().unwrap();
    cursor["ack_events"] = json!(events + 1);
    fs::write(
        fixture.cursor_file(),
        serde_json::to_vec(&cursor).expect("cursor JSON"),
    )
    .expect("write tampered cursor");

    let output = fixture.import(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "cursor_invalid");
    assert_eq!(fixture.status()["head"], 2);

    let tampered = fs::read(fixture.cursor_file()).expect("tampered bytes");
    let refused = fixture.import(&["--start"]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(stdout_json(&refused)["error"]["class"], "cursor_present");
    assert_eq!(
        fs::read(fixture.cursor_file()).expect("cursor bytes"),
        tampered,
        "--start must never replace or repair the existing cursor file"
    );

    let fresh = fixture.temp.path().join("cursor-fresh");
    let restart = run_import_at(&fixture.store, &fixture.manifest, &fresh, &["--start"]);
    assert_ok(&restart);
    let summary = stdout_json(&restart);
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(summary["progress"]["replayed"], 2);
    assert_eq!(fixture.status()["head"], 2);
}

#[test]
fn start_never_replaces_existing_or_interrupted_cursor_state() {
    let fixture = Fixture::new();
    let chunk = fixture.chunk("one.ndjson", GEN_ONE);
    fixture.manifest("bind", &[chunk]);
    assert_ok(&fixture.import(&["--start"]));
    let before = fs::read(fixture.cursor_file()).expect("cursor bytes");

    let refused = fixture.import(&["--start"]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(stdout_json(&refused)["error"]["class"], "cursor_present");
    assert_eq!(
        fs::read(fixture.cursor_file()).expect("cursor bytes"),
        before
    );

    fs::write(fixture.cursor_file(), b"{broken").expect("corrupt cursor");
    let corrupt = fs::read(fixture.cursor_file()).expect("corrupt bytes");
    let refused = fixture.import(&["--start"]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(stdout_json(&refused)["error"]["class"], "cursor_present");
    assert_eq!(
        fs::read(fixture.cursor_file()).expect("cursor bytes"),
        corrupt,
        "a corrupt cursor is refused, not overwritten"
    );

    let interrupted = fixture.temp.path().join("cursor-interrupted");
    fs::create_dir(&interrupted).unwrap();
    fs::set_permissions(&interrupted, fs::Permissions::from_mode(0o700)).unwrap();
    let temp_file = interrupted.join(".cursor.json.tmp");
    fs::write(&temp_file, b"partial write").unwrap();
    let refused = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &interrupted,
        &["--start"],
    );
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        stdout_json(&refused)["error"]["class"],
        "cursor_interrupted"
    );
    assert_eq!(fs::read(&temp_file).unwrap(), b"partial write");

    let spooled = fixture.temp.path().join("cursor-spooled");
    fs::create_dir(&spooled).unwrap();
    fs::set_permissions(&spooled, fs::Permissions::from_mode(0o700)).unwrap();
    let spool_file = spooled.join("qoredb-import-spool-000000-deadbeef");
    fs::write(&spool_file, b"spool bytes").unwrap();
    let refused = run_import_at(&fixture.store, &fixture.manifest, &spooled, &["--start"]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        stdout_json(&refused)["error"]["class"],
        "cursor_interrupted"
    );
    assert_eq!(fs::read(&spool_file).unwrap(), b"spool bytes");

    let fresh = fixture.temp.path().join("cursor-fresh");
    let started = run_import_at(&fixture.store, &fixture.manifest, &fresh, &["--start"]);
    assert_ok(&started);
    let summary = stdout_json(&started);
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(summary["progress"]["replayed"], 1);
    assert_eq!(fixture.status()["head"], 1);
}

#[test]
fn a_declared_10tb_sequence_fits_the_metadata_caps_without_chunk_files() {
    let fixture = Fixture::new();
    let count = 78_125usize;
    let bytes = 128u64 * 1024 * 1024;
    assert!(count as u64 * bytes > 10_000_000_000_000);
    assert!(count as u64 * bytes <= 16 * 1024u64.pow(4));
    let text = metadata_manifest("ten-tb", count, bytes);
    fs::write(&fixture.manifest, &text).expect("metadata-only manifest");

    let output = fixture.import(&["--start"]);
    assert_eq!(output.status.code(), Some(1));
    let summary = stdout_json(&output);
    assert_eq!(
        summary["error"]["class"], "chunk_unreadable",
        "the manifest must pass caps and fail only when the first chunk file is opened"
    );
    assert_eq!(summary["chunks"]["total"], count as u64);
    assert_eq!(summary["progress"]["committed"], 0);
    assert_eq!(summary["bytes"]["declared_raw_verified"], 0);
    assert_eq!(summary["limits"]["chunk_bytes"], bytes);
    let manifest_cap = summary["limits"]["total_declared_bytes"].as_u64().unwrap();
    assert_eq!(manifest_cap, 16 * 1024u64.pow(4));
    assert_eq!(2_000_000_000_000_000u64.div_ceil(manifest_cap), 114);
    assert_eq!(fixture.status()["head"], 0);
    assert_eq!(fixture.status()["events"], 0);
    assert_eq!(
        fs::read_dir(&fixture.source).unwrap().count(),
        1,
        "metadata-only coverage must not create chunk files"
    );
    assert_no_spools(&fixture.cursor);
}

#[test]
fn chunk_and_count_caps_have_small_controls() {
    let fixture = Fixture::new();
    let max = 128u64 * 1024 * 1024;
    let digest = "0".repeat(64);
    fixture.manifest_raw(&json!({
        "schema": "qoredb.import/v1",
        "namespace": "cap",
        "chunks": [{"file": "max.ndjson", "bytes": max, "sha256": digest}],
    }));
    let max_cursor = fixture.temp.path().join("cursor-max");
    let output = run_import_at(&fixture.store, &fixture.manifest, &max_cursor, &["--start"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stdout_json(&output)["error"]["class"],
        "chunk_unreadable",
        "128 MiB must be accepted by the per-chunk cap"
    );

    fixture.manifest_raw(&json!({
        "schema": "qoredb.import/v1",
        "namespace": "cap",
        "chunks": [{"file": "over.ndjson", "bytes": max + 1, "sha256": digest}],
    }));
    let over_cursor = fixture.temp.path().join("cursor-over");
    let output = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &over_cursor,
        &["--start"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "chunk_too_large");
    assert!(
        !over_cursor.exists(),
        "manifest cap refusals happen before cursor creation"
    );

    fs::write(
        &fixture.manifest,
        metadata_manifest("count-cap", 131_073, 0),
    )
    .expect("count-cap manifest");
    let count_cursor = fixture.temp.path().join("cursor-count");
    let output = run_import_at(
        &fixture.store,
        &fixture.manifest,
        &count_cursor,
        &["--start"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout_json(&output)["error"]["class"], "manifest_cap");
    assert!(
        !count_cursor.exists(),
        "manifest cap refusals happen before cursor creation"
    );
}

#[test]
fn usage_errors_are_rejected_before_touching_the_manifest() {
    let fixture = Fixture::new();
    for args in [
        vec![
            "import".to_string(),
            fixture.store.to_string_lossy().into_owned(),
            fixture.manifest.to_string_lossy().into_owned(),
            fixture.cursor.to_string_lossy().into_owned(),
            "--limit".to_string(),
            "0".to_string(),
        ],
        vec![
            "import".to_string(),
            fixture.store.to_string_lossy().into_owned(),
            fixture.manifest.to_string_lossy().into_owned(),
            fixture.cursor.to_string_lossy().into_owned(),
            "--mystery".to_string(),
        ],
        vec![
            "import".to_string(),
            fixture.store.to_string_lossy().into_owned(),
            fixture.manifest.to_string_lossy().into_owned(),
        ],
    ] {
        let output = qoredb().args(&args).output().expect("run import");
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(
            output.stdout.is_empty(),
            "usage errors must not print a summary: {args:?}"
        );
    }
}
