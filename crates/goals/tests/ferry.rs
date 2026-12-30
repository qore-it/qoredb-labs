//! Count all temporary/settled target assignments at every live cut.
#[path = "ferry/calendar.rs"]
mod calendar;
#[path = "ferry/finite.rs"]
mod finite;
#[path = "folio_pilot/logs.rs"]
mod logs;

use calendar::{Tile, horizons};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/ferry-protocol.md");
const TILES: &[u8] = include_bytes!("../../../docs/research/landing-protocol.md");

#[test]
fn best_single_settlement_peaks() {
    let rows = (0..=5)
        .map(|j| {
            let result = horizons(Tile::new(j));
            assert!(result.two.lower <= result.two.upper && result.ten.lower <= result.ten.upper);
            assert!(result.two.lower <= result.two.fixed_lower);
            assert!(result.two.double_buffer_floor() > calendar::RAM);
            assert!(result.two.adaptive_floor() > calendar::RAM * 2);
            assert!(result.ten.adaptive_floor() > calendar::RAM * 8);
            result.report
        })
        .collect::<Vec<_>>();
    let counts = finite::verify();
    println!(
        "\nQOREDB_FERRY {}",
        json!({"schema":"qoredb-goals/ferry/v1",
        "protocol_sha256":sha256_hex(PLAN),"landing_protocol_sha256":sha256_hex(TILES),
        "synthetic":true,"hardware_timing":false,"promotion":false,"deployment_authorized":false,
        "qualification_evidence":false,"finite":counts,"variants":rows})
    );
}
