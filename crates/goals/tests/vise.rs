//! A late but feasible set of IDs can invalidate early replay addresses.
#[path = "vise/finite.rs"]
mod finite;
#[path = "vise/pressure.rs"]
mod pressure;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/vise-protocol.md");
const RIVET: &[u8] = include_bytes!("../../../docs/research/rivet-protocol.md");
const DAY: u128 = 86_400 * 180_100;
const WEEK: u128 = 7 * DAY;

#[test]
fn revealed_suffix_has_capacity_but_changes_the_inverse() {
    let rows = [2, 10].map(|pb| {
        let n = (pb * 1_000_000_000 - 8_640_000) * 1801;
        let cases = [28, 36].map(|b| {
            let p = pressure::panel(n, b);
            assert_eq!(p.answers + DAY, p.prefix / 2);
            assert_eq!(p.drained, 3 * p.prefix / 8);
            assert!(p.sectors < p.answers && p.sectors + DAY == p.drained);
            p.report
        });
        json!({"pb":pb,"old_names":n,"cases":cases})
    });
    println!(
        "\nQOREDB_VISE {}",
        json!({"schema":"qoredb-goals/vise/v1",
            "protocol_sha256":sha256_hex(PLAN),"rivet_protocol_sha256":sha256_hex(RIVET),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "qualification_evidence":false,"deployment_authorized":false,
            "finite":finite::verify(),"week":WEEK,"day":DAY,"rows":rows})
    );
}
