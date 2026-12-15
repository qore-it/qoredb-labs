//! Demand-driven auto tier reads: strict flags, readiness echo and a
//! memory-only verification cache that saves external bytes, changes no format
//! and starts empty after a restart.

use crate::{harness::*, wire::*};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const SEEDED: u64 = 6;
const ROWS: u64 = 2;
const DEFAULT_BUDGET: u64 = 1_048_576;
const MAX_BUDGET: u64 = 16_777_216;
const PAYLOAD: usize = 512;

const COUNTERS: &[&str] = &[
    "resident_ranges",
    "resident_bytes",
    "protected_ranges",
    "protected_bytes",
    "hits",
    "misses",
    "admissions",
    "evictions",
    "promotions",
    "demotions",
    "oversized",
    "singletons",
    "races",
    "saved_bytes",
    "build_us",
];

fn payload(i: u64) -> String {
    format!("{i:0>width$}", width = PAYLOAD)
}

fn tier_cache(client: &mut Client) -> Value {
    client.ok(json!({"op":"tier_cache"}))
}

fn tier_reads(client: &mut Client) -> Value {
    client.ok(json!({"op":"tier_reads"}))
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

fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

fn tree(dir: &Path) -> Vec<(String, u64)> {
    let mut entries: Vec<(String, u64)> = fs::read_dir(dir)
        .expect("read tier directory")
        .map(|entry| {
            let entry = entry.expect("tier entry");
            let bytes = entry.metadata().expect("tier metadata").len();
            (entry.file_name().to_string_lossy().into_owned(), bytes)
        })
        .collect();
    entries.sort();
    entries
}

/// Seed three two-transaction ranges, then move every range out so no durable
/// frame proof exists.
fn seed_external(temp: &tempfile::TempDir) -> (PathBuf, PathBuf, Value) {
    let (root, info) = init_store(temp);
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("seed.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .group(8)
            .partition(ROWS as usize, 0, 1)
            .tier(&directory, Some(5), false),
    );
    let mut client = Client::connect(&socket).unwrap();
    for i in 1..=SEEDED {
        assert_eq!(
            client.ok(commit(
                &format!("seed-{i}"),
                vec![put(&format!("doc-{i}"), &payload(i))]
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
    (root, directory, info)
}

#[test]
fn tier_cache_flags_are_strict_before_bind_and_readiness_echoes_auto() {
    let temp = workspace();
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let dir = directory.to_str().unwrap();
    let socket = temp.path().join("invalid.sock");
    let socket = socket.to_str().unwrap();
    let invalid: &[&[&str]] = &[
        &["--tier-cache-bytes=1024"],
        &["--tier-cache-bytes"],
        &["--tier-dir", dir, "--tier-cache-bytes=1024"],
        &[
            "--tier-dir",
            dir,
            "--tier-read=whole",
            "--tier-cache-bytes=1024",
        ],
        &[
            "--tier-dir",
            dir,
            "--tier-read=frame",
            "--tier-cache-bytes=1024",
        ],
        &["--tier-read=auto"],
        &[
            "--tier-dir",
            dir,
            "--tier-read=auto",
            "--tier-cache-bytes=0",
        ],
        &[
            "--tier-dir",
            dir,
            "--tier-read=auto",
            "--tier-cache-bytes=16777217",
        ],
        &[
            "--tier-dir",
            dir,
            "--tier-read=auto",
            "--tier-cache-bytes=abc",
        ],
        &[
            "--tier-dir",
            dir,
            "--tier-read=auto",
            "--tier-cache-bytes=-1",
        ],
        &["--tier-dir", dir, "--tier-read=auto", "--tier-cache-bytes="],
        &[
            "--tier-dir",
            dir,
            "--tier-read=auto",
            "--tier-cache-bytes=1",
            "--tier-cache-bytes=2",
        ],
    ];
    for flags in invalid {
        let mut args = vec!["serve", "missing", "--socket", socket];
        args.extend_from_slice(flags);
        let out = run_cli(&args);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
    }
    assert!(!Path::new(socket).exists());

    let serve = String::from_utf8(run_cli(&["help", "serve"]).stdout).unwrap();
    for needle in [
        "--tier-cache-bytes",
        "--tier-read whole|frame|auto",
        "1048576",
        "16777216",
        "verification record in memory",
    ] {
        assert!(
            serve.contains(needle),
            "serve help misses {needle}: {serve}"
        );
    }
    let request = String::from_utf8(run_cli(&["help", "request"]).stdout).unwrap();
    assert!(request.contains("tier_cache"), "{request}");

    let temp = workspace();
    let (root, info) = init_store(&temp);

    let plain = temp.path().join("plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain));
    assert!(server.ready["tier_read"].is_null(), "{}", server.ready);
    assert!(
        server.ready["tier_cache_bytes"].is_null(),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&plain).unwrap();
    let idle = tier_cache(&mut client);
    assert_eq!(idle["store_id"], info["store_id"], "{idle}");
    assert_eq!(idle["mode"], "whole", "{idle}");
    assert_eq!(idle["budget_bytes"], 0, "{idle}");
    for key in COUNTERS {
        assert_eq!(idle[*key], 0, "unbound {key}: {idle}");
    }
    stop(&mut server, &mut client);

    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("auto.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("auto"),
    );
    assert_eq!(server.ready["tier_read"], json!("auto"), "{}", server.ready);
    assert_eq!(
        server.ready["tier_cache_bytes"],
        json!(DEFAULT_BUDGET),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let cache = tier_cache(&mut client);
    assert_eq!(cache["store_id"], info["store_id"], "{cache}");
    assert_eq!(cache["mode"], "auto", "{cache}");
    assert_eq!(cache["budget_bytes"], DEFAULT_BUDGET, "{cache}");
    for key in COUNTERS {
        assert_eq!(cache[*key], 0, "fresh {key}: {cache}");
    }
    for key in ["protected_limit", "entry_limit"] {
        assert!(cache[key].is_u64(), "{key} is not a number: {cache}");
    }
    stop(&mut server, &mut client);

    let socket = temp.path().join("explicit.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("auto")
            .tier_cache_bytes(MAX_BUDGET),
    );
    assert_eq!(
        server.ready["tier_cache_bytes"],
        json!(MAX_BUDGET),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(tier_cache(&mut client)["budget_bytes"], MAX_BUDGET);
    let document = temp.path().join("tier_cache.json");
    fs::write(&document, "{\"op\":\"tier_cache\"}").unwrap();
    let requested = run_cli(&[
        "request",
        "--socket",
        socket.to_str().unwrap(),
        document.to_str().unwrap(),
    ]);
    assert_success(&requested, "request tier_cache");
    let requested = stdout_json(&requested);
    assert_eq!(requested["mode"], "auto", "{requested}");
    assert_eq!(requested["budget_bytes"], MAX_BUDGET, "{requested}");
    stop(&mut server, &mut client);
}

#[test]
fn auto_learns_a_range_in_memory_without_a_format_change_and_forgets_on_restart() {
    let temp = workspace();
    let (root, directory, info) = seed_external(&temp);
    let before = tree(&directory);
    let budget = 65_536;
    let socket = temp.path().join("auto.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, false)
            .tier_read("auto")
            .tier_cache_bytes(budget),
    );
    assert_eq!(server.ready["tier_read"], json!("auto"), "{}", server.ready);
    assert_eq!(
        server.ready["tier_cache_bytes"],
        json!(budget),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(tier_cache(&mut client)["store_id"], info["store_id"]);
    assert_eq!(
        tier_reads(&mut client)["mode"],
        json!("auto"),
        "tier_reads admits auto"
    );

    let cut = client.ok(json!({"op":"pin","branch":"main"}));
    let cold_before = tier_reads(&mut client);
    let cold = client.ok(json!({"op":"point","cut":cut,"entity":"doc-1","selector":"latest"}));
    assert_eq!(cold["operation"]["payload"], json!(payload(1)), "{cold}");
    let learned = tier_cache(&mut client);
    assert_eq!(learned["misses"], 1, "one cold external range: {learned}");
    assert_eq!(learned["hits"], 0, "{learned}");
    assert_eq!(learned["resident_ranges"], 1, "{learned}");
    assert_eq!(
        learned["resident_bytes"],
        116 + 36 * ROWS,
        "one two-position verification record: {learned}"
    );
    assert!(
        learned["resident_bytes"].as_u64().unwrap() < (SEEDED as usize * PAYLOAD) as u64,
        "payload is never retained: {learned}"
    );
    let cold_after = tier_reads(&mut client);
    assert!(
        cold_after["whole_reads"].as_u64().unwrap() > cold_before["whole_reads"].as_u64().unwrap(),
        "an uncovered cold point fetches whole: {cold_after}"
    );
    assert_eq!(
        cold_after["frame_reads"], cold_before["frame_reads"],
        "{cold_after}"
    );

    let warm = client.ok(json!({"op":"point","cut":cut,"entity":"doc-2","selector":"latest"}));
    assert_eq!(warm["operation"]["payload"], json!(payload(2)), "{warm}");
    let warm_cache = tier_cache(&mut client);
    assert_eq!(warm_cache["misses"], 1, "{warm_cache}");
    assert_eq!(warm_cache["hits"], 1, "{warm_cache}");
    assert_eq!(warm_cache["resident_ranges"], 1, "{warm_cache}");
    assert_eq!(
        warm_cache["resident_bytes"],
        116 + 36 * ROWS,
        "{warm_cache}"
    );
    let warm_reads = tier_reads(&mut client);
    assert!(
        warm_reads["frame_reads"].as_u64().unwrap() > cold_after["frame_reads"].as_u64().unwrap(),
        "a warmed point reads one original frame: {warm_reads}"
    );
    assert_eq!(
        warm_reads["whole_reads"], cold_after["whole_reads"],
        "a warmed point fetches no whole range: {warm_reads}"
    );

    let scan_before = tier_reads(&mut client);
    let feed = client.ok(json!({"op":"feed","cut":cut,"after":0}));
    assert_eq!(
        feed["items"].as_array().map(Vec::len),
        Some(SEEDED as usize)
    );
    let audit = client.ok(json!({"op":"audit","cut":cut,"after":0}));
    assert_eq!(audit["transactions"], SEEDED, "{audit}");
    let scan_after = tier_reads(&mut client);
    assert!(
        scan_after["whole_reads"].as_u64().unwrap() > scan_before["whole_reads"].as_u64().unwrap(),
        "feed and audit remain whole: {scan_after}"
    );
    assert_eq!(
        scan_after["frame_reads"], scan_before["frame_reads"],
        "{scan_after}"
    );
    stop(&mut server, &mut client);

    assert_eq!(
        tree(&directory),
        before,
        "auto reads changed the tier format"
    );
    let index = stdout_json(&run_cli(&[
        "status",
        root.to_str().unwrap(),
        "--frame-index",
        "--tier-dir",
        directory.to_str().unwrap(),
    ]));
    assert_store_id(&index["store_id"]);
    assert_eq!(index["head"], SEEDED, "{index}");
    assert!(
        index["external_ranges"].as_u64().unwrap_or(0) >= 1,
        "{index}"
    );
    assert_eq!(index["through"], 0, "no durable coverage: {index}");
    assert_eq!(index["ranges"], 0, "no durable ranges: {index}");
    assert_eq!(index["proof_bytes"], 0, "no durable proofs: {index}");

    let socket = temp.path().join("restart.sock");
    let mut server = Server::start(
        &ServeSpec::new(&root, &socket)
            .tier(&directory, None, true)
            .tier_read("auto")
            .tier_cache_bytes(budget),
    );
    assert_eq!(
        server.ready["tier_cache_bytes"],
        json!(budget),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).unwrap();
    let reset = tier_cache(&mut client);
    assert_eq!(reset["budget_bytes"], budget, "{reset}");
    assert_eq!(reset["misses"], 0, "auto resets at restart: {reset}");
    assert_eq!(reset["hits"], 0, "{reset}");
    assert_eq!(reset["resident_ranges"], 0, "{reset}");

    let cut = client.ok(json!({"op":"pin","branch":"main"}));
    let paused_before = tier_reads(&mut client);
    let replayed = client.ok(json!({"op":"point","cut":cut,"entity":"doc-1","selector":"latest"}));
    assert_eq!(
        replayed["operation"]["payload"],
        json!(payload(1)),
        "{replayed}"
    );
    let relearned = tier_cache(&mut client);
    assert_eq!(
        relearned["misses"], 1,
        "a restart drops transient learning: {relearned}"
    );
    assert_eq!(relearned["resident_ranges"], 1, "{relearned}");
    let paused_after = tier_reads(&mut client);
    assert!(
        paused_after["whole_reads"].as_u64().unwrap()
            > paused_before["whole_reads"].as_u64().unwrap(),
        "paused still serves a cold whole read: {paused_after}"
    );
    let again = client.ok(json!({"op":"point","cut":cut,"entity":"doc-2","selector":"latest"}));
    assert_eq!(again["operation"]["payload"], json!(payload(2)), "{again}");
    assert_eq!(tier_cache(&mut client)["hits"], 1, "paused still learns");
    let tier = client.ok(json!({"op":"tier"}));
    assert_eq!(tier["options"]["paused"], true, "{tier}");
    assert_eq!(tier["moved_transactions"], 0, "{tier}");
    stop(&mut server, &mut client);
}
