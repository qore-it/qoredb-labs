//! Opt-in frame packing: strict flag admission, the readiness switch, the
//! packing report, live and reopened reads after the durable marker, and the
//! original compact/partition behaviour across policies.

use crate::harness::*;
use crate::wire::*;

use std::collections::BTreeMap;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PACKING_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "through",
    "mode",
    "packed_layout",
    "batches",
    "transactions",
    "independent",
    "temporal",
    "unchanged",
    "input_bytes",
    "output_bytes",
    "saved_bytes",
    "anchor_bytes",
];

const PACKING_COUNTERS: &[&str] = &[
    "batches",
    "transactions",
    "independent",
    "temporal",
    "unchanged",
    "input_bytes",
    "output_bytes",
    "saved_bytes",
    "anchor_bytes",
];

fn assert_packing_report(report: &Value, mode: &str) {
    for field in PACKING_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "packing report misses {field}: {report}"
        );
    }
    assert!(report["store_id"].is_array(), "{report}");
    assert!(report["head"].as_u64().is_some(), "{report}");
    assert!(report["through"].as_u64().is_some(), "{report}");
    assert_eq!(report["mode"], json!(mode), "{report}");
    assert!(report["packed_layout"].is_boolean(), "{report}");
    for counter in PACKING_COUNTERS {
        assert!(
            report[*counter].as_u64().is_some(),
            "{counter} is not a count: {report}"
        );
    }
}

fn assert_counters_zero(report: &Value) {
    for counter in PACKING_COUNTERS {
        assert_eq!(
            report[*counter],
            json!(0),
            "{counter} reset on bind: {report}"
        );
    }
}

fn assert_classification(report: &Value) {
    let transactions = report["transactions"].as_u64().expect("transactions");
    let classified = ["independent", "temporal", "unchanged"]
        .iter()
        .map(|field| report[*field].as_u64().expect(field))
        .sum::<u64>();
    assert_eq!(
        classified, transactions,
        "every installed frame is independent, temporal or unchanged: {report}"
    );
    let input = report["input_bytes"].as_u64().expect("input");
    let output = report["output_bytes"].as_u64().expect("output");
    let saved = report["saved_bytes"].as_u64().expect("saved");
    assert!(
        input >= output,
        "packing cannot store more than the compact winner: {report}"
    );
    assert_eq!(
        saved,
        input - output,
        "saved bytes are the difference: {report}"
    );
}

fn wait_partitions(client: &mut Client, through: u64) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(json!({"op": "partitions"}));
        if state["through"] == json!(through) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "partitions did not settle through {through}: {state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_packing(client: &mut Client, through: u64, mode: &str, temporal: bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(json!({"op": "packing"}));
        let settled = state["through"].as_u64() == Some(through)
            && state["batches"].as_u64().unwrap_or(0) >= 1
            && state["packed_layout"] == json!(true)
            && state["mode"] == json!(mode)
            && (!temporal || state["temporal"].as_u64().unwrap_or(0) >= 1);
        if settled {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "packing did not settle through {through}: {state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

/// Deterministic high-entropy printable payload: repeated records that still
/// contain no compressible literal runs.
pub(crate) fn entropy(seed: u64, len: usize) -> String {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (b'!' + (state % 94) as u8) as char
        })
        .collect()
}

/// A near-copy: the same body with four changed bytes, so an earlier put is a
/// legal dictionary for the next one.
fn tweak(base: &str, seed: u64) -> String {
    let mut bytes = base.as_bytes().to_vec();
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    for _ in 0..4 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let at = (state as usize) % bytes.len();
        bytes[at] = b'!' + ((state >> 11) % 94) as u8;
    }
    String::from_utf8(bytes).expect("ascii payload")
}

fn point_payload(root: &Path, entity: &str, label: &str) -> Value {
    let output = run_cli(&["point", root.to_str().expect("utf-8 root"), entity]);
    assert_success(&output, label);
    stdout_json(&output)["operation"]["payload"].clone()
}

fn live_payload(client: &mut Client, entity: &str) -> Value {
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    client.ok(json!({"op": "point", "cut": cut, "entity": entity, "selector": "latest"}))
        ["operation"]["payload"]
        .clone()
}

fn assert_ready_mode(ready: &Value, mode: &str) {
    assert_eq!(ready["frame_packing"], json!(mode), "{ready}");
}

fn assert_live_reads(client: &mut Client, expected: &BTreeMap<String, String>) {
    for (entity, payload) in expected {
        assert_eq!(
            &live_payload(client, entity),
            &json!(payload.as_str()),
            "{entity}"
        );
    }
}

fn assert_cli_reads(root: &Path, expected: &BTreeMap<String, String>, label: &str) {
    for (entity, payload) in expected {
        assert_eq!(
            &point_payload(root, entity, label),
            &json!(payload.as_str()),
            "{entity}"
        );
    }
}

fn partition_spec(root: &Path, socket: &Path, packing: Option<&str>) -> ServeSpec {
    let mut spec = ServeSpec::new(root, socket).partition(4, 0, 1);
    spec.extra.push("--compact-frames".into());
    if let Some(mode) = packing {
        spec.extra.push("--frame-packing".into());
        spec.extra.push(mode.into());
    }
    spec
}

#[test]
fn frame_packing_is_refused_before_open() {
    let temp = workspace();
    let socket = temp.path().join("packing.sock");
    let socket_text = socket.to_str().expect("utf-8 socket");
    let cases: &[(&[&str], &str)] = &[
        (
            &["--frame-packing", "independent"],
            "requires --compact-frames",
        ),
        (
            &["--frame-packing=temporal", "--partition-rows=4"],
            "requires --compact-frames",
        ),
        (
            &[
                "--frame-packing=off",
                "--partition-rows=4",
                "--compact-frames",
            ],
            "must be independent or temporal",
        ),
        (
            &[
                "--frame-packing",
                "off",
                "--partition-rows=4",
                "--compact-frames",
            ],
            "must be independent or temporal",
        ),
        (
            &[
                "--frame-packing=zip",
                "--partition-rows=4",
                "--compact-frames",
            ],
            "must be independent or temporal",
        ),
        (
            &[
                "--frame-packing=Independent",
                "--partition-rows=4",
                "--compact-frames",
            ],
            "must be independent or temporal",
        ),
        (
            &["--frame-packing=independent", "--compact-frames"],
            "partition-rows",
        ),
        (&["--frame-packing", "planned"], "requires --compact-frames"),
        (
            &["--frame-packing", "adaptive"],
            "requires --compact-frames",
        ),
        (
            &[
                "--frame-packing=wide",
                "--partition-rows=4",
                "--compact-frames",
            ],
            "--frame-packing must be independent or temporal, got \"wide\"",
        ),
    ];
    for (flags, expected) in cases {
        let mut args = vec!["serve", "missing", "--socket", socket_text];
        args.extend_from_slice(flags);
        let output = run_cli(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{flags:?} was not a usage refusal: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected),
            "{flags:?} stderr misses {expected:?}: {stderr}"
        );
        assert!(!socket.exists(), "{flags:?} bound a socket");
    }

    // A complete spelling gets past admission and fails only because ROOT is absent.
    for mode in ["temporal", "planned", "adaptive"] {
        let flag = format!("--frame-packing={mode}");
        let output = run_cli(&[
            "serve",
            "missing",
            "--socket",
            socket_text,
            "--partition-rows=4",
            "--compact-frames",
            &flag,
        ]);
        assert_ne!(
            output.status.code(),
            Some(2),
            "{mode}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !stderr.contains("--frame-packing"),
            "{mode} was reported as a flag error: {stderr}"
        );
    }
}

#[test]
fn help_documents_packing_modes_and_charges() {
    let help = run_cli(&["help", "serve"]);
    assert_success(&help, "help serve");
    let text = String::from_utf8(help.stdout).expect("utf-8 help");
    for needle in [
        "--frame-packing",
        "independent",
        "temporal",
        "planned",
        "adaptive",
        "codec 3",
        "codec 4",
        "32768",
        "no 'off' spelling",
        "irreversible",
        "back up first",
        "anchor_bytes",
        "one extra anchor frame",
        "packing_plan",
        "4096",
        "adaptive: keep at least 7/8",
        "candidate_reads",
    ] {
        assert!(text.contains(needle), "help serve misses {needle}");
    }
    let request = run_cli(&["help", "request"]);
    assert_success(&request, "help request");
    let text = String::from_utf8(request.stdout).expect("utf-8 help");
    for needle in [
        "\"op\":\"packing\"",
        "\"op\":\"packing_plan\"",
        "anchor_bytes",
        "packed_layout",
        "candidate_reads",
        "selected_reads",
        "score_units",
    ] {
        assert!(text.contains(needle), "help request misses {needle}");
    }
    let root = run_cli(&["help"]);
    assert_success(&root, "help");
    let text = String::from_utf8(root.stdout).expect("utf-8 help");
    assert!(
        text.contains("--frame-packing"),
        "main help misses the flag"
    );
}

#[test]
fn packing_defaults_off_and_reports_zero_counters() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("off.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    assert_ready_mode(&server.ready, "off");
    assert_eq!(
        server.ready["compact_frames"],
        json!(false),
        "{}",
        server.ready
    );

    let mut client = Client::connect(&socket).expect("connect");
    let report = client.ok(json!({"op": "packing"}));
    assert_packing_report(&report, "off");
    assert_eq!(report["packed_layout"], json!(false), "{report}");
    assert_eq!(report["through"], json!(0), "{report}");
    assert_counters_zero(&report);

    assert_eq!(
        client.ok(commit("pack-off", vec![put("doc", "plain")]))["sequence"],
        json!(1)
    );
    assert_eq!(live_payload(&mut client, "doc"), json!("plain"));
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert_eq!(
        point_payload(&root, "doc", "point without a policy"),
        json!("plain")
    );
}

#[path = "packing/records.rs"]
mod records;

#[path = "packing/plan.rs"]
pub(crate) mod plan;
