//! Black-box tests for the opt-in coded scrub: strict flag validation, the
//! readiness switch, the disabled status, a healthy repeating sweep that repairs
//! a real missing shard, and a degraded binding that holds one missing group
//! until an explicit return.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};

use crate::harness::*;
use crate::support::*;
use crate::wire::Client;

#[path = "scrub/degraded.rs"]
mod degraded;
#[path = "scrub/healthy.rs"]
mod healthy;
#[path = "scrub/support.rs"]
mod support;

use support::{assert_not_admitted, assert_scrub_status, stop, with_scrub};

#[test]
fn code_scrub_flags_are_validated_before_binding() {
    let temp = workspace();
    let (root, _info) = init_store(&temp);
    let code = code_root(&temp, "scrub-code");

    let plain = temp.path().join("plain.sock");
    let output = run_cli(&[
        "serve",
        path_of(&root),
        "--socket",
        path_of(&plain),
        "--code-scrub-ms",
        "25",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--code-scrub-ms requires --tier-code"),
        "the coded requirement was not named: {stderr}"
    );
    assert!(!plain.exists(), "a refused serve must not bind");

    let tier = temp.path().join("strict-tier");
    fs::create_dir(&tier).expect("tier directory");
    let strict = temp.path().join("strict.sock");
    let output = run_cli(&[
        "serve",
        path_of(&root),
        "--socket",
        path_of(&strict),
        "--tier-dir",
        path_of(&tier),
        "--code-scrub-ms",
        "25",
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--code-scrub-ms requires --tier-code"),
        "a strict tier directory must not accept the coded scrub"
    );
    assert!(!strict.exists(), "a refused serve must not bind");

    for (index, value) in ["0", "60001", "abc", ""].into_iter().enumerate() {
        let socket = temp.path().join(format!("invalid-{index}.sock"));
        let output = run_cli(&[
            "serve",
            path_of(&root),
            "--socket",
            path_of(&socket),
            "--tier-code",
            path_of(&code),
            "--code-scrub-ms",
            value,
        ]);
        assert_eq!(
            output.status.code(),
            Some(2),
            "--code-scrub-ms {value:?} was not a usage refusal: {output:?}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--code-scrub-ms"),
            "the interval flag was not named: {stderr}"
        );
        assert!(
            !socket.exists(),
            "a refused serve must not bind for {value:?}"
        );
    }
}

#[test]
fn the_scrub_needs_all_slots_or_one_whole_missing_group() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);
    // Two whole groups are absent: the paused tier still opens, the scrub must not.
    for slot in 0..4 {
        let hidden = remove_slot_dir(&seeded.code, slot);
        fs::remove_dir_all(&hidden).expect("discard removed shards");
    }
    let socket = temp.path().join("two-groups.sock");
    let failed = Server::start_expect_exit(
        &with_scrub(
            ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, true),
            25,
        ),
        Duration::from_secs(20),
    );
    assert!(
        !failed.status.success(),
        "the scrub bound with two whole groups missing: {}",
        failed.stderr
    );
    assert!(
        failed.stderr.to_lowercase().contains("code scrub"),
        "the refusal named something else: {}",
        failed.stderr
    );
    assert!(
        !socket.exists(),
        "a refused serve must not keep its socket: {}",
        failed.stdout
    );
}

#[test]
fn readiness_and_status_report_the_scrub_only_when_requested() {
    let temp = workspace();
    let seeded = seed_code(&temp, 4);

    let socket = temp.path().join("legacy.sock");
    let mut server =
        Server::start(&ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, false));
    assert!(
        server.ready.get("code_scrub_ms").is_none(),
        "an older readiness line must stay exact: {}",
        server.ready
    );
    assert_eq!(server.ready["tier_code"], json!(true), "{}", server.ready);
    let mut client = Client::connect(&socket).expect("connect unscrubbed code");
    let disabled = client.ok(json!({"op": "code_scrub"}));
    assert_scrub_status(&disabled);
    assert_eq!(disabled["interval_ms"], Value::Null, "{disabled}");
    assert_eq!(disabled["phase"], json!("disabled"), "{disabled}");
    assert_eq!(disabled["held_group"], Value::Null, "{disabled}");
    assert_eq!(disabled["passes"], json!(0), "{disabled}");
    assert_eq!(disabled["verified_through"], json!(0), "{disabled}");
    assert_eq!(disabled["verified_ranges"], json!(0), "{disabled}");
    assert_not_admitted(&mut client, json!({"op": "code_scrub_return", "group": 0}));
    stop(&mut server, &mut client);

    let socket = temp.path().join("enabled.sock");
    let mut server = Server::start(&with_scrub(
        ServeSpec::new(&seeded.root, &socket).tier_code(&seeded.code, None, false),
        60_000,
    ));
    assert_eq!(
        server.ready["code_scrub_ms"],
        json!(60000),
        "the largest interval is accepted: {}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("connect scrubbed code");
    let state = client.ok(json!({"op": "code_scrub"}));
    assert_scrub_status(&state);
    assert_eq!(state["interval_ms"], json!(60000), "{state}");
    assert_ne!(state["phase"], json!("disabled"), "{state}");
    stop(&mut server, &mut client);
}
