//! Heddle: fit 12 B suffixes and 6 B ordinals in nine 8 B lines.
#[path = "heddle/check.rs"]
mod check;
#[path = "heddle/finite.rs"]
mod finite;
#[path = "heddle/layout.rs"]
mod layout;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/heddle-protocol.md");

#[test]
fn fit_scan_and_touch_bound() {
    let layout = layout::verify();
    let finite = finite::verify();
    let proof = finite::proof();
    let value = json!({
        "marker": "QOREDB_HEDDLE",
        "schema": "qoredb-goals/heddle/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "tile_bytes": layout::TILE_BYTES,
        "scan_bytes": layout::NAME_BYTES,
        "changed_bytes": layout::CHANGE_BYTES,
        "wide_tile_bytes": layout::WIDE_TILE_BYTES,
        "layout": layout,
        "proof": proof,
        "finite": finite,
        "independent":check::verify(),
    });
    let compact = serde_json::to_string(&value).expect("compact json");
    let reparsed: serde_json::Value = serde_json::from_str(&compact).expect("json parses");
    assert_eq!(reparsed, value);
    println!("\nQOREDB_HEDDLE {compact}");
}
