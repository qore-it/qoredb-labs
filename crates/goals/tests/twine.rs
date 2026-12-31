//! Twine: one-page exclusion rules over polynomial suffixes modulo 337.
#[path = "twine/arena.rs"]
mod arena;
#[path = "twine/finite.rs"]
mod finite;
#[path = "twine/growth.rs"]
mod growth;
#[path = "twine/math.rs"]
mod math;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/twine-protocol.md");
const NEEDLE: &[u8] = include_bytes!("../../../docs/research/needle-protocol.md");

#[test]
fn twine_experiment() {
    let body = json!({
        "schema": "qoredb-goals/twine/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "needle_protocol_sha256": sha256_hex(NEEDLE),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "math": math::verify(),
        "finite": finite::verify(),
        "growth": growth::verify()
    });
    println!("\nQOREDB_TWINE {body}");
}
