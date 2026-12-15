//! Explicit tier protection: strict flags, effective readiness options and the
//! live `tier_mirror` high-water accounting over a seeded external prefix.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::harness::*;
use crate::tier_seed::*;
use crate::wire::*;

const UNLIMITED: u64 = u64::MAX;

const LIVE_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "options",
    "through",
    "ranges",
    "bytes",
    "passes",
    "pending",
    "limited",
    "checked_ranges",
    "primary_read_bytes",
    "mirror_read_bytes",
    "written_bytes",
    "created",
    "repaired_primary",
    "repaired_mirror",
    "work_us",
    "max_work_us",
];

const LIVE_COUNTERS: &[&str] = &[
    "through",
    "ranges",
    "bytes",
    "passes",
    "checked_ranges",
    "primary_read_bytes",
    "mirror_read_bytes",
    "written_bytes",
    "created",
    "repaired_primary",
    "repaired_mirror",
    "work_us",
    "max_work_us",
];

fn assert_live_fields(state: &Value) {
    for field in LIVE_FIELDS {
        assert!(
            state.get(*field).is_some(),
            "live tier_mirror misses {field}: {state}"
        );
    }
    assert!(state["store_id"].is_array(), "{state}");
    assert!(state["options"].is_object(), "{state}");
    assert!(state["pending"].is_boolean(), "{state}");
    assert!(state["limited"].is_boolean(), "{state}");
    for counter in LIVE_COUNTERS {
        assert!(
            state[counter].as_u64().is_some(),
            "{counter} is not a count: {state}"
        );
    }
}

/// The effective options are the only mirror fact the readiness line carries.
fn assert_effective_options(mirror: &Value, directory: &Path) {
    let options = mirror.as_object().expect("mirror options object");
    let mut keys: Vec<&String> = options.keys().collect();
    keys.sort();
    assert_eq!(keys, ["interval_ms", "max_bytes"], "unexpected mirror keys");
    assert!(!mirror.to_string().contains(directory.to_str().unwrap()));
}

#[test]
fn mirror_flags_are_strict_and_checked_before_open() {
    let temp = workspace();
    let socket = temp.path().join("strict.sock");
    let socket = socket.to_str().unwrap();
    let tier = temp.path().join("tier");
    fs::create_dir(&tier).unwrap();
    let tier = tier.to_str().unwrap();
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    let mirror = mirror.to_str().unwrap();
    let root = temp.path().join("strict-root");
    fs::create_dir(&root).unwrap();
    let root = root.to_str().unwrap();
    let linked = temp.path().join("linked-mirror");
    std::os::unix::fs::symlink(mirror, &linked).unwrap();
    let linked = linked.to_str().unwrap();
    let file = temp.path().join("mirror-file");
    fs::write(&file, b"not a directory").unwrap();
    let file = file.to_str().unwrap();

    let cases: &[&[&str]] = &[
        &["--mirror-ms=10"],
        &["--mirror-max-bytes=1024"],
        &["--mirror-dir"],
        &["--mirror-dir="],
        &["--mirror-dir", mirror],
        &["--tier-paused", "--mirror-dir", mirror],
        &[
            "--mirror-dir",
            mirror,
            "--mirror-dir",
            mirror,
            "--tier-dir",
            tier,
        ],
        &["--tier-dir", tier, "--mirror-dir", tier],
        &["--tier-dir", tier, "--mirror-dir", "missing-mirror"],
        &["--tier-dir", tier, "--mirror-dir", mirror, "--mirror-ms=0"],
        &[
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--mirror-ms=60001",
        ],
        &[
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--mirror-ms=quick",
        ],
        &[
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--mirror-max-bytes=0",
        ],
        &[
            "--tier-dir",
            tier,
            "--mirror-dir",
            mirror,
            "--mirror-max-bytes=huge",
        ],
        &["--tier-dir", tier, "--mirror-dir", root],
        &["--tier-dir", tier, "--mirror-dir", linked],
        &["--tier-dir", tier, "--mirror-dir", file],
    ];
    for flags in cases {
        let mut args = vec!["serve", root, "--socket", socket];
        args.extend_from_slice(flags);
        let out = run_cli(&args);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
    }
    // Nothing was served, so no socket and no mirror binding were created.
    assert!(!Path::new(socket).exists());
    assert!(range_objects(Path::new(mirror)).is_empty());

    let help = String::from_utf8(run_cli(&["help", "serve"]).stdout).unwrap();
    for needle in [
        "--mirror-dir",
        "--mirror-ms",
        "--mirror-max-bytes",
        "outside ROOT and --tier-dir",
        "does not stop explicitly requested protection",
    ] {
        assert!(help.contains(needle), "serve help misses {needle}");
    }
}

#[test]
fn readiness_reports_effective_mirror_options_and_never_the_path() {
    let temp = workspace();
    let seed = seed_tier(&temp, 4);

    let plain_socket = temp.path().join("plain.sock");
    let mut plain =
        Server::start(&ServeSpec::new(&seed.root, &plain_socket).tier(&seed.tier, None, true));
    assert!(plain.ready["mirror"].is_null(), "{}", plain.ready);
    let mut client = Client::connect(&plain_socket).unwrap();
    assert!(graceful_shutdown(&mut client));
    assert!(plain.wait_exit(Duration::from_secs(10)).success());
    drop(client);

    let default = temp.path().join("default-mirror");
    fs::create_dir(&default).unwrap();
    let socket = temp.path().join("default.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seed.root, &socket)
            .tier(&seed.tier, None, true)
            .mirror(&default, None, None),
    );
    assert_eq!(
        server.ready["mirror"],
        json!({"interval_ms":1000,"max_bytes":UNLIMITED})
    );
    assert_effective_options(&server.ready["mirror"], &default);
    let mut client = Client::connect(&socket).unwrap();
    assert_eq!(
        client.ok(json!({"op":"tier_mirror"}))["options"],
        server.ready["mirror"]
    );
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    drop(client);

    let explicit = temp.path().join("explicit-mirror");
    fs::create_dir(&explicit).unwrap();
    let socket = temp.path().join("explicit.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seed.root, &socket)
            .tier(&seed.tier, None, true)
            .mirror(&explicit, Some(7), Some(4096)),
    );
    assert_eq!(
        server.ready["mirror"],
        json!({"interval_ms":7,"max_bytes":4096})
    );
    assert_effective_options(&server.ready["mirror"], &explicit);
    let text = server.ready.to_string();
    assert!(
        !text.contains(explicit.to_str().unwrap()),
        "readiness line leaks the mirror path: {text}"
    );
    let mut client = Client::connect(&socket).unwrap();
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn a_paused_tier_still_protects_the_external_prefix() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("mirror");
    fs::create_dir(&mirror).unwrap();
    let socket = temp.path().join("protect.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seed.root, &socket)
            .tier(&seed.tier, None, true)
            .mirror(&mirror, Some(5), None),
    );
    assert_eq!(
        server.ready["mirror"],
        json!({"interval_ms":5,"max_bytes":UNLIMITED})
    );
    let mut client = Client::connect(&socket).unwrap();
    let state = wait(&mut client, json!({"op":"tier_mirror"}), |state| {
        state["pending"] == false && state["through"] == json!(seed.external_through)
    });
    assert_live_fields(&state);
    assert_eq!(state["store_id"], seed.info["store_id"]);
    assert_eq!(state["head"], json!(seed.head));
    assert_eq!(state["external_through"], json!(seed.external_through));
    assert_eq!(state["external_ranges"], json!(seed.external_ranges));
    assert_eq!(state["external_bytes"], json!(seed.external_bytes));
    assert_eq!(state["options"], server.ready["mirror"]);
    assert_eq!(state["ranges"], json!(seed.external_ranges), "{state}");
    assert_eq!(state["bytes"], seed.external_bytes, "{state}");
    assert!(state["passes"].as_u64().unwrap() >= 1, "{state}");
    assert_eq!(state["limited"], false, "{state}");
    assert!(
        state["checked_ranges"].as_u64().unwrap() >= seed.external_ranges,
        "{state}"
    );
    assert_eq!(state["created"], seed.external_ranges, "{state}");
    assert_eq!(state["written_bytes"], seed.external_bytes, "{state}");

    // The external prefix is paused, so the copy is the only work happening.
    let tier = client.ok(json!({"op":"tier"}));
    assert_eq!(tier["options"]["paused"], true, "{tier}");
    assert_eq!(range_objects(&mirror).len(), seed.external_ranges as usize);
    assert_eq!(range_bytes(&mirror), seed.external_bytes);

    // A second status repeats one interval and never lowers the high water.
    let again = client.ok(json!({"op":"tier_mirror"}));
    assert_live_fields(&again);
    assert!(again["through"].as_u64() >= state["through"].as_u64());
    assert!(again["ranges"].as_u64() >= state["ranges"].as_u64());
    assert!(again["bytes"].as_u64() >= state["bytes"].as_u64());
    assert!(again["passes"].as_u64() >= state["passes"].as_u64());

    // The operator CLI reports the same protection as one JSON answer.
    let document = temp.path().join("mirror.json");
    fs::write(&document, "{\"op\":\"tier_mirror\"}").unwrap();
    let out = run_cli(&[
        "request",
        document.to_str().unwrap(),
        "--socket",
        socket.to_str().unwrap(),
    ]);
    assert_success(&out, "request tier_mirror");
    let reported = stdout_json(&out);
    assert_live_fields(&reported);
    assert_eq!(reported["store_id"], seed.info["store_id"]);
    assert_eq!(reported["options"], server.ready["mirror"]);
    assert!(reported["through"].as_u64().unwrap() >= state["through"].as_u64().unwrap());

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

#[test]
fn a_byte_cap_bounds_each_pass_and_stays_pending() {
    let temp = workspace();
    let seed = seed_tier(&temp, 8);
    let mirror = temp.path().join("capped");
    fs::create_dir(&mirror).unwrap();
    let socket = temp.path().join("capped.sock");
    let mut server = Server::start(
        &ServeSpec::new(&seed.root, &socket)
            .tier(&seed.tier, None, true)
            .mirror(&mirror, Some(200), Some(1)),
    );
    assert_eq!(
        server.ready["mirror"],
        json!({"interval_ms":200,"max_bytes":1})
    );
    let mut client = Client::connect(&socket).unwrap();
    let state = wait(&mut client, json!({"op":"tier_mirror"}), |state| {
        state["limited"] == true
    });
    assert_live_fields(&state);
    assert_eq!(state["options"], json!({"interval_ms":200,"max_bytes":1}));
    assert_eq!(state["pending"], true, "{state}");
    assert_eq!(state["store_id"], seed.info["store_id"]);
    assert_eq!(state["external_ranges"], json!(seed.external_ranges));
    assert!(
        (range_objects(&mirror).len() as u64) < seed.external_ranges,
        "a one-byte cap cannot protect the whole prefix"
    );
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
