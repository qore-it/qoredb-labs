//! Static directory and literal role-byte experiment for Dogleg.
#[path = "run_labels/map.rs"]
mod map;
#[path = "dogleg/page.rs"]
mod page;
#[path = "dogleg/pairs.rs"]
mod pairs;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/dogleg-protocol.md");

#[test]
fn linked_route_and_child() {
    let geometry = pairs::verify();
    let codec = page::verify();
    assert_eq!(pairs::CHILDREN, page::CHILDREN);
    assert_eq!(geometry["access"]["offset"]["hit_worst_sectors"], 4);
    assert_eq!(geometry["access"]["aligned"]["hit_worst_sectors"], 6);
    println!(
        "\nQOREDB_DOGLEG_ROUTES {}",
        json!({"schema":"qoredb-reference/dogleg-routes/v1",
        "protocol_sha256":sha256_hex(PLAN),"synthetic":true,"hardware_timing":false,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "pairs":geometry,"page":codec})
    );
}
