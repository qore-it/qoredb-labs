//! Shared proof lookup: strict flag admission, the readiness echo, the
//! `tier_proofs` report and one verified catalog or transient record serving
//! both frames of a paired temporal reference through real service and history
//! requests.

use crate::harness::*;
use crate::packing::entropy;
use crate::packing::plan::tweak_tail;
use crate::wire::*;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

const HEAD: u64 = 6;
const SEALED: u64 = 3;
const ROWS: usize = 3;
const PROOF_LEN: u64 = 116 + 36 * ROWS as u64;
const PAYLOAD: usize = 3072;
const DEFAULT_CACHE: u64 = 1_048_576;

const PROOF_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "through",
    "mode",
    "shared",
    "catalog_lookups",
    "catalog_bytes",
    "cache_lookups",
    "cache_bytes",
    "frame_reads",
    "frame_bytes",
    "anchor_reads",
    "anchor_bytes",
    "reuses",
    "reused_bytes",
];

const PROOF_COUNTERS: &[&str] = &[
    "catalog_lookups",
    "catalog_bytes",
    "cache_lookups",
    "cache_bytes",
    "frame_reads",
    "frame_bytes",
    "anchor_reads",
    "anchor_bytes",
    "reuses",
    "reused_bytes",
];

fn tier_proofs(client: &mut Client) -> Value {
    client.ok(json!({"op": "tier_proofs"}))
}

fn tier_reads(client: &mut Client) -> Value {
    client.ok(json!({"op": "tier_reads"}))
}

fn count(state: &Value, key: &str) -> u64 {
    state[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} is not a count: {state}"))
}

fn delta(before: &Value, after: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for key in PROOF_COUNTERS {
        out.insert(
            (*key).to_string(),
            json!(count(after, key) - count(before, key)),
        );
    }
    Value::Object(out)
}

fn assert_report(report: &Value, mode: &str, shared: bool) {
    let fields = report
        .as_object()
        .unwrap_or_else(|| panic!("tier_proofs is not an object: {report}"));
    assert_eq!(
        fields.len(),
        PROOF_FIELDS.len(),
        "tier_proofs must carry exactly the 15 documented fields: {report}"
    );
    for field in PROOF_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "tier_proofs misses {field}: {report}"
        );
    }
    assert_store_id(&report["store_id"]);
    assert!(report["head"].as_u64().is_some(), "{report}");
    assert!(report["through"].as_u64().is_some(), "{report}");
    assert_eq!(report["mode"], json!(mode), "{report}");
    assert_eq!(report["shared"], json!(shared), "{report}");
    for counter in PROOF_COUNTERS {
        assert!(report[*counter].as_u64().is_some(), "{counter}: {report}");
    }
}

fn assert_zero(report: &Value) {
    for counter in PROOF_COUNTERS {
        assert_eq!(
            report[*counter],
            json!(0),
            "{counter} is not zero: {report}"
        );
    }
}

fn assert_frame_sum(report: &Value) {
    let lookups =
        count(report, "catalog_lookups") + count(report, "cache_lookups") + count(report, "reuses");
    assert_eq!(
        count(report, "frame_reads"),
        lookups,
        "frame_reads must equal every proof-served frame: {report}"
    );
}

fn assert_state(latest: &Value, shared: bool) {
    assert_frame_sum(latest);
    let anchors = count(latest, "anchor_reads");
    if shared {
        assert_eq!(count(latest, "reuses"), anchors, "{latest}");
    } else {
        assert_eq!(count(latest, "reuses"), 0, "{latest}");
        assert_eq!(count(latest, "reused_bytes"), 0, "{latest}");
    }
    assert!(
        count(latest, "anchor_bytes") <= count(latest, "frame_bytes"),
        "anchor bytes are a frame-byte subset: {latest}"
    );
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

fn point_exact(client: &mut Client, transaction: u64, expected: &str) -> Value {
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let version = client.ok(json!({
        "op": "point",
        "cut": cut,
        "entity": "doc",
        "selector": format!("exact:{transaction}:0"),
    }));
    assert_eq!(
        version["operation"]["payload"],
        json!(expected),
        "exact:{transaction}:0"
    );
    version
}

struct Pair {
    root: PathBuf,
    directory: PathBuf,
    first: String,
    middle: String,
    latest: String,
}

/// Seal one three-version chain plus fillers, pack the middle version against
/// its verified predecessor, and move every sealed range out with no durable
/// proof.
fn seed_pair(temp: &tempfile::TempDir) -> Pair {
    let (root, _) = init_store(temp);
    let directory = temp.path().join("tier");
    fs::create_dir(&directory).unwrap();
    let socket = temp.path().join("seed.sock");
    let first = entropy(9_100, PAYLOAD);
    let middle = tweak_tail(&first, 16);
    let latest = tweak_tail(&middle, 120);
    let mut spec = ServeSpec::new(&root, &socket)
        .partition(ROWS, ROWS as u64, 1)
        .tier(&directory, Some(5), false);
    spec.extra.push("--compact-frames".into());
    spec.extra.push("--frame-packing".into());
    spec.extra.push("temporal".into());
    let mut server = Server::start(&spec);
    let mut client = Client::connect(&socket).unwrap();
    for (index, payload) in [&first, &middle, &latest].into_iter().enumerate() {
        let tx = index as u64 + 1;
        let receipt = client.ok(commit(
            &format!("pair-{tx}"),
            vec![put_at("doc", (tx * 10) as i64, payload)],
        ));
        assert_eq!(receipt["sequence"], json!(tx), "{receipt}");
    }
    for index in 1..=ROWS as u64 {
        let receipt = client.ok(commit(
            &format!("filler-{index}"),
            vec![put(&format!("filler-{index}"), "filler")],
        ));
        assert_eq!(receipt["sequence"], json!(3 + index), "{receipt}");
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let packing = client.ok(json!({"op": "packing"}));
        if packing["through"].as_u64() == Some(SEALED)
            && packing["packed_layout"] == json!(true)
            && packing["mode"] == json!("temporal")
            && packing["temporal"].as_u64().unwrap_or(0) >= 1
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "temporal packing did not settle: {packing}"
        );
        thread::sleep(Duration::from_millis(5));
    }
    wait_for(&mut client, json!({"op": "tier"}), |state| {
        state["through"] == SEALED
            && state["sealed_through"] == SEALED
            && state["pending"] == json!(false)
            && state["partitions"] == state["sealed_partitions"]
    });
    stop(&mut server, &mut client);
    Pair {
        root,
        directory,
        first,
        middle,
        latest,
    }
}

#[path = "tier_proofs/flags.rs"]
mod flags;

#[path = "tier_proofs/paired.rs"]
mod paired;

#[path = "tier_proofs/auto.rs"]
mod auto;
