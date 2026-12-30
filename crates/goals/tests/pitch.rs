//! Distinguish a reachable burst of carries from an amortized split cost.
#[path = "pitch/finite.rs"]
mod finite;
#[path = "pitch/spacing.rs"]
mod spacing;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/pitch-protocol.md");
const SHUTTLE: &[u8] = include_bytes!("../../../docs/research/shuttle-protocol.md");
const DAY: u128 = 86_400 * 180_100;
const WEEK: u128 = 7 * DAY;

#[test]
fn spacing_and_concurrent_bursts() {
    let rows = [2, 10].map(|pb| {
        let n = (pb * 1_000_000_000 - 8_640_000) * 1801;
        let grid = spacing::grid(n);
        let samples = [(4, 1), (8, 2), (16, 3), (21, 4), (32, 6)]
            .map(|(b, d)| spacing::Burst::new(n, b, d).report());
        json!({"pb":pb,"old_names":n,"samples":samples,"grid_sha256":sha256_hex(&grid)})
    });
    println!(
        "\nQOREDB_PITCH {}",
        json!({
            "schema":"qoredb-goals/pitch/v1","protocol_sha256":sha256_hex(PLAN),
            "shuttle_protocol_sha256":sha256_hex(SHUTTLE),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,
            "day":DAY,"week":WEEK,"rows":rows,"finite":finite::verify(),
            "construction":spacing::check_small()
        })
    );
}
