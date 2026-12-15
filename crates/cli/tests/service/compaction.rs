//! Opt-in compact sealing: strict flag binding, the readiness switch, the
//! compaction report, read/reopen and backup compatibility after the layout
//! changes, all through the operator binary.

use crate::harness::*;
use crate::wire::*;

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const COMPACTION_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "through",
    "enabled",
    "compact_layout",
    "batches",
    "transactions",
    "compacted",
    "preserved",
    "input_bytes",
    "output_bytes",
    "saved_bytes",
];

const COMPACTION_COUNTERS: &[&str] = &[
    "batches",
    "transactions",
    "compacted",
    "preserved",
    "input_bytes",
    "output_bytes",
    "saved_bytes",
];

fn assert_compaction_report(report: &Value) {
    for field in COMPACTION_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "compaction report misses {field}: {report}"
        );
    }
    assert!(report["store_id"].is_array(), "{report}");
    assert!(report["head"].as_u64().is_some(), "{report}");
    assert!(report["through"].as_u64().is_some(), "{report}");
    assert!(report["enabled"].is_boolean(), "{report}");
    assert!(report["compact_layout"].is_boolean(), "{report}");
    for counter in COMPACTION_COUNTERS {
        assert!(
            report[*counter].as_u64().is_some(),
            "{counter} is not a count: {report}"
        );
    }
}

fn assert_counters_zero(report: &Value) {
    for counter in COMPACTION_COUNTERS {
        assert_eq!(
            report[*counter],
            json!(0),
            "{counter} did not reset on bind: {report}"
        );
    }
}

fn payload(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(1);
    (0..24)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (b'a' + (state % 26) as u8) as char
        })
        .collect()
}

fn wait_compaction(client: &mut Client, through: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(json!({"op": "compaction"}));
        if state["through"].as_u64() == Some(through)
            && state["enabled"] == json!(true)
            && state["compact_layout"] == json!(true)
            && state["compacted"].as_u64().unwrap_or(0) >= 1
        {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "compaction did not settle through {through}: {state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn point_payload(root: &Path, entity: &str) -> Value {
    let output = run_cli(&["point", root.to_str().expect("utf-8 root"), entity]);
    assert_success(&output, "point after compact sealing");
    stdout_json(&output)["operation"]["payload"].clone()
}

#[test]
fn compact_frames_requires_explicit_partition_rows_before_open() {
    let temp = workspace();
    let socket = temp.path().join("compact.sock");
    let socket_text = socket.to_str().expect("utf-8 socket");
    let cases: &[&[&str]] = &[&["--compact-frames"], &["--compact-frames=yes"]];
    for flags in cases {
        let mut args = vec!["serve", "missing", "--socket", socket_text];
        args.extend_from_slice(flags);
        let output = run_cli(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{flags:?} was not refused before open: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!socket.exists(), "{flags:?} bound a socket");
    }
    let help = run_cli(&["help", "serve"]);
    assert_success(&help, "help serve");
    let text = String::from_utf8(help.stdout).expect("utf-8 help");
    for needle in [
        "--compact-frames",
        "codec 2",
        "older operators",
        "--no-trim",
    ] {
        assert!(text.contains(needle), "help serve misses {needle}");
    }
}

#[test]
fn compact_frames_defaults_off_and_reports_zero_counters() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("default.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    assert_eq!(server.ready["trim_on_close"], true);
    assert_eq!(
        server.ready["compact_frames"],
        json!(false),
        "{}",
        server.ready
    );

    let mut client = Client::connect(&socket).expect("connect");
    let report = client.ok(json!({"op": "compaction"}));
    assert_compaction_report(&report);
    assert_eq!(report["enabled"], json!(false), "{report}");
    assert_eq!(report["compact_layout"], json!(false), "{report}");
    assert_counters_zero(&report);
    assert_eq!(report["through"], json!(0), "{report}");

    assert_eq!(
        client.ok(commit("default-compact", vec![put("doc", "plain")]))["sequence"],
        json!(1)
    );
    assert_eq!(client.ok(info_request())["head"], json!(1));
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert_eq!(point_payload(&root, "doc"), json!("plain"));
}

#[test]
fn compact_layout_survives_reopen_and_keeps_reads_and_backup() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("compact.sock");
    let mut spec = ServeSpec::new(&root, &socket).partition(2, 0, 1);
    spec.extra.push("--compact-frames".into());
    spec.extra.push("--no-trim".into());
    let mut server = Server::start(&spec);
    assert_eq!(server.ready["trim_on_close"], false);
    assert_eq!(
        server.ready["compact_frames"],
        json!(true),
        "{}",
        server.ready
    );

    let mut expected = Vec::new();
    let mut client = Client::connect(&socket).expect("connect");
    for tx in 1..=8u64 {
        let mut mutations = Vec::new();
        for slot in 0..8u64 {
            let entity = format!("doc-{tx}-{slot}");
            let payload = payload(tx * 16 + slot);
            expected.push((entity.clone(), payload.clone()));
            mutations.push(put_at(&entity, (tx * 16 + slot) as i64, &payload));
        }
        assert_eq!(
            client.ok(commit(&format!("compact-{tx}"), mutations))["sequence"],
            json!(tx)
        );
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = client.ok(json!({"op": "partitions"}));
        if state["through"] == json!(8) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "partitions did not settle: {state}"
        );
        thread::sleep(Duration::from_millis(5));
    }
    let report = wait_compaction(&mut client, 8);
    assert_compaction_report(&report);
    assert_eq!(report["enabled"], json!(true), "{report}");
    assert_eq!(report["compact_layout"], json!(true), "{report}");
    assert!(report["batches"].as_u64().unwrap_or(0) >= 1, "{report}");
    let transactions = report["transactions"].as_u64().expect("transactions");
    let compacted = report["compacted"].as_u64().expect("compacted");
    let preserved = report["preserved"].as_u64().expect("preserved");
    assert!(transactions >= 1, "{report}");
    assert!(compacted >= 1, "{report}");
    assert_eq!(
        compacted + preserved,
        transactions,
        "every newly sealed transaction is compacted or preserved: {report}"
    );
    let input = report["input_bytes"].as_u64().expect("input");
    let output = report["output_bytes"].as_u64().expect("output");
    let saved = report["saved_bytes"].as_u64().expect("saved");
    assert!(
        input > output,
        "compact selections must be smaller: {report}"
    );
    assert_eq!(
        saved,
        input - output,
        "saved bytes are the difference: {report}"
    );

    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    for (entity, payload) in &expected {
        assert_eq!(&point_payload(&root, entity), &json!(payload.as_str()));
    }

    let status = run_cli(&["status", root.to_str().expect("utf-8 root"), "--partitions"]);
    assert_success(&status, "status after compact layout");
    let status = stdout_json(&status);
    assert_eq!(status["through"], json!(8));

    let mut server = Server::start(&spec);
    assert_eq!(
        server.ready["compact_frames"],
        json!(true),
        "{}",
        server.ready
    );
    let mut client = Client::connect(&socket).expect("reconnect");
    let reopened = client.ok(json!({"op": "compaction"}));
    assert_compaction_report(&reopened);
    assert_eq!(reopened["enabled"], json!(true), "{reopened}");
    assert_eq!(reopened["compact_layout"], json!(true), "{reopened}");
    assert_eq!(reopened["through"], json!(8), "{reopened}");
    assert_counters_zero(&reopened);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    let package = temp.path().join("compact-backup");
    let restored = temp.path().join("compact-restored");
    for (op, source, destination) in [
        ("backup", &root, &package),
        ("restore", &package, &restored),
    ] {
        let output = run_cli(&[
            op,
            source.to_str().expect("utf-8 source"),
            destination.to_str().expect("utf-8 destination"),
        ]);
        assert_success(&output, op);
    }
    for (entity, payload) in &expected {
        assert_eq!(&point_payload(&restored, entity), &json!(payload.as_str()));
    }
}
