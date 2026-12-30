//! Adversarial pressure on rebuilding disjoint membership regions.
#[path = "toll/finite.rs"]
mod finite;
#[path = "toll/pressure.rs"]
mod pressure;
#[path = "toll/spaced.rs"]
mod spaced;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/toll-protocol.md");

#[test]
fn pressure_on_whole_region_checks() {
    let stock = [2u128, 10].map(|pb| pressure::report(1801 * (pb * 1_000_000_000 - 8_640_000)));
    println!(
        "\nQOREDB_TOLL {}",
        json!({"schema":"qoredb-goals/toll/v1",
        "protocol_sha256":sha256_hex(PLAN),"synthetic":true,"qualification_evidence":false,
        "hardware_timing":false,"promotion":false,"deployment_authorized":false,
        "front":pressure::DAY,"arrivals":pressure::WEEK,
        "cases":stock,"games":finite::verify(),"spaced":spaced::verify()})
    );
}
