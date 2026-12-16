//! Shared fixtures and status assertions for the opt-in coded scrub tests.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::harness::*;
use crate::shards::objects;
use crate::support::SLOTS;
use crate::wire::{Client, Reply, graceful_shutdown};

pub const PHASES: [&str; 6] = [
    "disabled",
    "idle",
    "scanning",
    "waiting",
    "returning",
    "complete",
];

const SCRUB_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "interval_ms",
    "phase",
    "held_group",
    "target_through",
    "target_ranges",
    "through",
    "ranges",
    "passes",
    "verified_through",
    "verified_ranges",
    "work",
    "return_work",
];

const WORK_FIELDS: &[&str] = &[
    "scanned_ranges",
    "shard_bytes",
    "record_bytes",
    "route_bytes",
    "pair_checks",
    "pair_rejections",
    "members",
    "work_us",
    "max_work_us",
];

const MEMBER_FIELDS: &[&str] = &[
    "checked",
    "missing",
    "damaged",
    "created",
    "repaired",
    "read_bytes",
    "written_bytes",
    "readback_bytes",
];

pub fn with_scrub(mut spec: ServeSpec, interval_ms: u64) -> ServeSpec {
    spec.extra.push("--code-scrub-ms".into());
    spec.extra.push(interval_ms.to_string().into());
    spec
}

pub fn stop(server: &mut Server, client: &mut Client) {
    assert!(graceful_shutdown(client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}

/// Polls the scrub status until the predicate holds, bounded by wall clock.
pub fn wait_scrub(client: &mut Client, settled: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let state = client.ok(json!({"op": "code_scrub"}));
        if settled(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "the coded scrub did not settle within 60s: {state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

pub fn count(value: &Value, label: &str) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{label} is not a count: {value}"))
}

/// A return that is not admitted must say so: an error reply or a false answer,
/// never `true`.
pub fn assert_not_admitted(client: &mut Client, request: Value) {
    match client.call(request.clone()) {
        Reply::Error { code, message } => {
            assert!(
                !code.is_empty() && !message.is_empty(),
                "empty refusal for {request}: {code} / {message}"
            );
        }
        Reply::Result(value) => assert_eq!(
            value,
            json!(false),
            "a refused return was admitted: {request} -> {value}"
        ),
    }
}

fn assert_work(label: &str, work: &Value) {
    for field in WORK_FIELDS {
        assert!(work.get(*field).is_some(), "{label} misses {field}: {work}");
    }
    for field in [
        "scanned_ranges",
        "shard_bytes",
        "record_bytes",
        "route_bytes",
        "pair_checks",
        "pair_rejections",
        "work_us",
        "max_work_us",
    ] {
        count(&work[field], &format!("{label}.{field}"));
    }
    assert!(
        count(&work["work_us"], "work_us") >= count(&work["max_work_us"], "max_work_us"),
        "{label} max work exceeds the total: {work}"
    );
    let members = work["members"]
        .as_array()
        .unwrap_or_else(|| panic!("{label}.members is not an array: {work}"));
    assert_eq!(members.len(), SLOTS, "{label} needs one record per slot");
    for (slot, member) in members.iter().enumerate() {
        for field in MEMBER_FIELDS {
            assert!(
                member.get(*field).is_some(),
                "{label}.members[{slot}] misses {field}: {member}"
            );
            count(&member[field], &format!("{label}.members[{slot}].{field}"));
        }
    }
}

pub fn assert_scrub_status(state: &Value) {
    for field in SCRUB_FIELDS {
        assert!(
            state.get(*field).is_some(),
            "code scrub status misses {field}: {state}"
        );
    }
    assert_store_id(&state["store_id"]);
    let phase = state["phase"]
        .as_str()
        .unwrap_or_else(|| panic!("phase is not a label: {state}"));
    assert!(
        PHASES.contains(&phase),
        "unknown scrub phase {phase:?}: {state}"
    );
    assert!(
        state["interval_ms"].is_null() || state["interval_ms"].as_u64().is_some(),
        "interval_ms must be a number or null: {state}"
    );
    assert!(
        phase == "disabled" || state["interval_ms"].as_u64().is_some(),
        "an enabled scrub must report its interval: {state}"
    );
    assert!(
        state["held_group"].is_null() || state["held_group"].as_u64().is_some(),
        "held_group must be a number or null: {state}"
    );
    for field in [
        "head",
        "external_through",
        "external_ranges",
        "external_bytes",
        "target_through",
        "target_ranges",
        "through",
        "ranges",
        "passes",
        "verified_through",
        "verified_ranges",
    ] {
        count(&state[field], field);
    }
    assert_work("work", &state["work"]);
    assert_work("return_work", &state["return_work"]);
}

/// Sum of ceil(length / 2) over every sealed range, derived from the shards.
pub fn half_shard_bytes(code: &Path) -> u64 {
    objects(code)
        .iter()
        .map(|object| {
            object
                .slots
                .first()
                .map(|(_, bytes)| bytes.len() as u64)
                .unwrap_or(0)
        })
        .sum()
}
