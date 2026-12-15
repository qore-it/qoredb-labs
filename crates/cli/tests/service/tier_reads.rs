//! External tier read modes: strict flag validation, readiness echo, proof
//! backfill for old ranges, paused frame lookups and the whole-mode control.

use crate::{harness::*, wire::*};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const SEEDED: u64 = 6;

fn cli(args: &[&str]) -> Value {
    let output = run_cli(args);
    assert_success(&output, args[0]);
    stdout_json(&output)
}

fn wait_for(client: &mut Client, request: Value, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(request.clone());
        if ready(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "unsettled {request}: {state}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn tier_reads(client: &mut Client) -> Value {
    client.ok(json!({"op":"tier_reads"}))
}

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

fn socket_string(path: &Path) -> String {
    path.to_str().expect("utf-8 socket").to_string()
}

/// Seed one sealed range per two transactions and move every range out while
/// the default whole read mode is in charge, so no proofs exist yet.
fn seed_external_ranges(temp: &tempfile::TempDir) -> (PathBuf, PathBuf) {
    let (root, _info) = init_store(temp);
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("seed.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .group(8)
            .partition(2, 0, 1)
            .tier(&directory, Some(5), false),
    );
    assert_eq!(
        server.ready["tier_read"],
        json!("whole"),
        "{}",
        server.ready
    );
    assert_eq!(
        server.ready["tier"],
        json!({"interval_ms":5,"paused":false}),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    for i in 1..=SEEDED {
        assert_eq!(
            client.ok(commit(
                &format!("seed-{i}"),
                vec![put(&format!("doc-{i}"), &format!("payload {i}"))]
            ))["sequence"],
            i
        );
    }
    let state = wait_for(&mut client, json!({"op":"tier"}), |state| {
        state["through"] == SEEDED
            && state["sealed_through"] == SEEDED
            && state["pending"] == false
            && state["partitions"] == state["sealed_partitions"]
    });
    assert!(state["partitions"].as_u64().unwrap_or(0) >= 1, "{state}");
    stop(&mut server, &mut client);
    (root, directory)
}

#[test]
fn tier_read_and_frame_index_flags_are_rejected_before_open() {
    let temp = workspace();
    let socket = temp.path().join("invalid.sock");
    let socket = socket.to_str().unwrap();
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let dir = directory.to_str().unwrap();
    let invalid: &[&[&str]] = &[
        &["--tier-read"],
        &["--tier-read=bogus"],
        &["--tier-read=frame"],
        &["--tier-read=whole"],
        &["--tier-dir", dir, "--tier-read=bogus"],
        &["--tier-dir", dir, "--tier-read="],
        &["--tier-dir", dir, "--tier-read=frame", "--tier-read=whole"],
    ];
    for flags in invalid {
        let mut args = vec!["serve", "missing", "--socket", socket];
        args.extend_from_slice(flags);
        let out = run_cli(&args);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
    }
    assert!(!Path::new(socket).exists());

    let root = temp.path().join("rejected-root");
    let root = root.to_str().unwrap();
    let refused: &[&[&str]] = &[
        &["status", root, "--frame-index", "--partitions"],
        &["status", root, "--frame-index", "--tier"],
        &["status", root, "--frame-index", "--tier-read=frame"],
        &["status", root, "--frame-index", "--frame-index"],
        &["status", root, "--frame-index", "--tier-dir"],
        &["init", root, "--frame-index"],
        &["init", root, "--tier-read=frame"],
    ];
    for args in refused {
        assert_eq!(run_cli(args).status.code(), Some(2), "{args:?}");
    }
    assert!(!Path::new(root).exists());

    let serve = String::from_utf8(run_cli(&["help", "serve"]).stdout).unwrap();
    for needle in ["--tier-read", "exactly one original transaction", "back up"] {
        assert!(
            serve.contains(needle),
            "serve help misses {needle}: {serve}"
        );
    }
    let status = String::from_utf8(run_cli(&["help", "status"]).stdout).unwrap();
    for needle in ["--frame-index", "mutually exclusive", "proof bytes"] {
        assert!(
            status.contains(needle),
            "status help misses {needle}: {status}"
        );
    }
    let request = String::from_utf8(run_cli(&["help", "request"]).stdout).unwrap();
    assert!(request.contains("tier_reads"), "{request}");
}

#[test]
fn readiness_echoes_the_requested_tier_read_without_inferring_a_binding() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);

    let plain = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain));
    assert!(server.ready["tier_read"].is_null(), "{}", server.ready);
    assert!(server.ready["tier"].is_null(), "{}", server.ready);
    assert_eq!(server.ready["group_size"], 1, "{}", server.ready);
    assert_eq!(server.ready["max_clients"], 16, "{}", server.ready);
    let mut client = Client::connect(&plain).unwrap();
    assert!(server.ready["maintenance"].is_object(), "{}", server.ready);
    assert!(server.ready["partition"].is_null(), "{}", server.ready);
    let state = tier_reads(&mut client);
    assert_eq!(state["mode"], "whole", "unbound reads use the default path");
    assert_eq!(state["pending"], false);
    assert_eq!(state["external_ranges"], 0, "{state}");
    assert_eq!(state["proof_bytes"], 0, "{state}");
    assert_eq!(state["frame_reads"], 0, "{state}");
    stop(&mut server, &mut client);

    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    for (name, requested, expected) in [
        ("default.sock", None, "whole"),
        ("explicit-whole.sock", Some("whole"), "whole"),
        ("frame.sock", Some("frame"), "frame"),
    ] {
        let socket = temp.path().join(name);
        let mut spec = ServeSpec::new(&root, &socket).tier(&directory, None, true);
        if let Some(mode) = requested {
            spec = spec.tier_read(mode);
        }
        let mut server = Server::start(&spec);
        assert_eq!(
            server.ready["tier_read"],
            json!(expected),
            "{name}: {}",
            server.ready
        );
        assert_eq!(
            server.ready["tier"],
            json!({"interval_ms":25,"paused":true}),
            "{name}: {}",
            server.ready
        );
        let mut client = Client::connect(&socket).unwrap();
        let state = tier_reads(&mut client);
        assert_eq!(state["mode"], json!(expected), "{name}: {state}");
        assert_eq!(state["proof_bytes"], 0, "{name}: {state}");
        assert_eq!(state["built_ranges"], 0, "{name}: {state}");
        stop(&mut server, &mut client);
    }
}

#[test]
fn frame_mode_backfills_proofs_and_answers_paused_point_reads() {
    let temp = workspace();
    let (root, directory) = seed_external_ranges(&temp);
    let root_text = root.to_str().unwrap().to_string();
    let dir_text = directory.to_str().unwrap().to_string();

    let socket = temp.path().join("frame.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, Some(5), false)
            .tier_read("frame"),
    );
    assert_eq!(server.ready["tier_read"], json!("frame"));
    let mut client = Client::connect(&socket).unwrap();
    let start = tier_reads(&mut client);
    assert_eq!(start["mode"], "frame", "{start}");
    assert_eq!(start["head"], SEEDED, "{start}");
    assert!(
        start["external_ranges"].as_u64().unwrap_or(0) >= 1,
        "{start}"
    );

    let proven = wait_for(&mut client, json!({"op":"tier_reads"}), |state| {
        state["pending"] == false
            && state["external_through"] == SEEDED
            && state["through"] == SEEDED
    });
    assert_eq!(proven["mode"], "frame", "{proven}");
    let range_count = proven["external_ranges"].as_u64().unwrap_or(0);
    assert!(range_count >= 1, "{proven}");
    assert_eq!(proven["ranges"], proven["external_ranges"], "{proven}");
    assert_eq!(
        proven["built_ranges"], proven["external_ranges"],
        "{proven}"
    );
    assert_eq!(proven["built_transactions"], SEEDED, "{proven}");
    assert!(
        proven["backfill_bytes"].as_u64().unwrap_or(0) > 0,
        "old ranges are backfilled debt: {proven}"
    );
    assert_eq!(
        proven["proof_bytes"],
        range_count * 40 + SEEDED * 36,
        "each range costs 40 plus 36 per position: {proven}"
    );
    let proofs = proven["proof_bytes"].clone();
    let ranges = json!(range_count);

    let document = temp.path().join("tier_reads.json");
    fs::write(&document, "{\"op\":\"tier_reads\"}").unwrap();
    let socket_text = socket_string(&socket);
    let requested = cli(&[
        "request",
        "--socket",
        socket_text.as_str(),
        document.to_str().unwrap(),
    ]);
    assert_eq!(requested["mode"], "frame", "{requested}");
    assert_eq!(requested["proof_bytes"], proofs, "{requested}");

    let cut = client.ok(json!({"op":"pin","branch":"main"}));
    let before = tier_reads(&mut client);
    let point = client.ok(json!({"op":"point","cut":cut,"entity":"doc-2","selector":"latest"}));
    assert_eq!(point["operation"]["payload"], json!("payload 2"), "{point}");
    assert_eq!(point["id"]["transaction"], 2, "{point}");
    let reads = tier_reads(&mut client);
    assert!(
        reads["frame_reads"].as_u64().unwrap_or(0) > before["frame_reads"].as_u64().unwrap_or(0),
        "one original transaction: {reads}"
    );
    assert_eq!(reads["whole_reads"], before["whole_reads"], "{reads}");
    assert!(
        reads["frame_bytes"].as_u64().unwrap_or(0) > before["frame_bytes"].as_u64().unwrap_or(0),
        "{reads}"
    );
    assert_eq!(reads["proof_bytes"], proofs, "unexpected rebuild: {reads}");
    stop(&mut server, &mut client);

    let socket = temp.path().join("paused.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("frame"),
    );
    assert_eq!(server.ready["tier_read"], json!("frame"));
    let mut client = Client::connect(&socket).unwrap();
    let idle = tier_reads(&mut client);
    assert_eq!(idle["mode"], "frame", "{idle}");
    assert_eq!(idle["head"], SEEDED, "{idle}");
    assert_eq!(idle["through"], SEEDED, "{idle}");
    assert_eq!(idle["ranges"], ranges, "{idle}");
    assert_eq!(idle["external_ranges"], ranges, "{idle}");
    assert_eq!(idle["proof_bytes"], proofs, "{idle}");
    assert_eq!(idle["built_ranges"], 0, "paused must not build: {idle}");
    assert_eq!(idle["built_transactions"], 0, "{idle}");
    assert_eq!(idle["backfill_bytes"], 0, "{idle}");

    let cut = client.ok(json!({"op":"pin","branch":"main"}));
    let before = tier_reads(&mut client);
    let point = client.ok(json!({"op":"point","cut":cut,"entity":"doc-1","selector":"latest"}));
    assert_eq!(point["operation"]["payload"], json!("payload 1"), "{point}");
    let reads = tier_reads(&mut client);
    assert!(
        reads["frame_reads"].as_u64().unwrap_or(0) > before["frame_reads"].as_u64().unwrap_or(0),
        "{reads}"
    );
    assert_eq!(reads["whole_reads"], before["whole_reads"], "{reads}");
    assert_eq!(reads["proof_bytes"], proofs, "paused rebuild: {reads}");

    // Feed and audit stay on the whole verified path in frame mode.
    let feed = client.ok(json!({"op":"feed","cut":cut,"after":0}));
    assert_eq!(
        feed["items"].as_array().map(Vec::len),
        Some(SEEDED as usize),
        "{feed}"
    );
    let audit = client.ok(json!({"op":"audit","cut":cut,"after":0}));
    assert_eq!(audit["transactions"], SEEDED, "{audit}");
    stop(&mut server, &mut client);

    let index = cli(&[
        "status",
        root_text.as_str(),
        "--frame-index",
        "--tier-dir",
        dir_text.as_str(),
    ]);
    assert_store_id(&index["store_id"]);
    assert_eq!(
        index.as_object().map(|object| object.len()),
        Some(7),
        "{index}"
    );
    assert_eq!(index["head"], SEEDED, "{index}");
    assert_eq!(index["external_through"], SEEDED, "{index}");
    assert_eq!(index["external_ranges"], ranges, "{index}");
    assert_eq!(index["through"], SEEDED, "{index}");
    assert_eq!(index["ranges"], ranges, "{index}");
    assert_eq!(index["proof_bytes"], proofs, "{index}");
    let missing = run_cli(&["status", root_text.as_str(), "--frame-index"]);
    assert_eq!(missing.status.code(), Some(1), "{missing:?}");
}

#[test]
fn whole_mode_control_still_serves_external_ranges_without_proofs() {
    let temp = workspace();
    let (root, directory) = seed_external_ranges(&temp);
    let socket = temp.path().join("control.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).tier(&directory, None, false));
    assert_eq!(server.ready["tier_read"], json!("whole"));
    let mut client = Client::connect(&socket).unwrap();
    let state = tier_reads(&mut client);
    assert_eq!(state["mode"], "whole", "{state}");
    assert_eq!(state["head"], SEEDED, "{state}");
    assert!(
        state["external_ranges"].as_u64().unwrap_or(0) >= 1,
        "{state}"
    );
    assert_eq!(state["proof_bytes"], 0, "{state}");
    assert_eq!(state["built_ranges"], 0, "{state}");
    assert_eq!(state["built_transactions"], 0, "{state}");
    assert_eq!(state["backfill_bytes"], 0, "{state}");

    let cut = client.ok(json!({"op":"pin","branch":"main"}));
    let before = tier_reads(&mut client);
    let point = client.ok(json!({"op":"point","cut":cut,"entity":"doc-1","selector":"latest"}));
    assert_eq!(point["operation"]["payload"], json!("payload 1"), "{point}");
    let reads = tier_reads(&mut client);
    assert_eq!(reads["frame_reads"], before["frame_reads"], "{reads}");
    assert!(
        reads["whole_reads"].as_u64().unwrap_or(0) > before["whole_reads"].as_u64().unwrap_or(0),
        "{reads}"
    );
    assert!(
        reads["whole_bytes"].as_u64().unwrap_or(0) > before["whole_bytes"].as_u64().unwrap_or(0),
        "{reads}"
    );
    assert_eq!(reads["proof_bytes"], 0, "{reads}");
    stop(&mut server, &mut client);

    let index = cli(&[
        "status",
        root.to_str().unwrap(),
        "--frame-index",
        "--tier-dir",
        directory.to_str().unwrap(),
    ]);
    assert_store_id(&index["store_id"]);
    assert_eq!(
        index.as_object().map(|object| object.len()),
        Some(7),
        "{index}"
    );
    assert_eq!(index["head"], SEEDED, "{index}");
    assert_eq!(index["external_through"], SEEDED, "{index}");
    assert!(
        index["external_ranges"].as_u64().unwrap_or(0) >= 1,
        "{index}"
    );
    assert_eq!(index["through"], 0, "no indexed coverage: {index}");
    assert_eq!(index["ranges"], 0, "no indexed ranges: {index}");
    assert_eq!(index["proof_bytes"], 0, "whole mode built proofs: {index}");
}
