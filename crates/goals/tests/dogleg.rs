//! Test linked route and membership reads under the same lost pair.
#[path = "dogleg/bill.rs"]
mod bill;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "slot_price/planes.rs"]
mod planes;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/dogleg-protocol.md");
const PRICE: &[u8] = include_bytes!("../../../docs/research/recompose-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;
const SLOTS: u128 = 21;
const CHILDREN: u128 = 8;

#[test]
fn price_linked_addresses() {
    let classes = (1..=planes::TRIANGLES)
        .map(|id| planes::Code::new(id).probes.map(|p| [2 * p, p + 1]))
        .collect::<Vec<_>>();
    let bytes = |k: u128| {
        16 + 40 * k
            + 20
            + (3 * (k * SLOTS * 7).div_ceil(15) * u128::from((k - 1).ilog2() + 1)).div_ceil(8)
    };
    assert!(bytes(CHILDREN) <= 512 && bytes(CHILDREN + 1) > 512);
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut results = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let variants = [104, 88].map(|w| bill::price(&p, &f, w));
        if pb == 2 {
            assert_eq!(variants[0]["rotated"]["fits"], 0);
            assert_eq!(variants[1]["aligned"]["fits"], 0);
            assert!(variants[1]["rotated"]["fits"].as_u64().unwrap() > 0);
            assert!(variants[1]["independent"]["fits"].as_u64().unwrap() > 0);
            assert_eq!(variants[1]["free_probes_scattered"]["fits"], 0);
        }
        results.push(json!({"control":f.report,"variants":variants}));
    }
    println!(
        "\nQOREDB_DOGLEG {}",
        json!({"schema":"qoredb-goals/dogleg/v1",
        "protocol_sha256":sha256_hex(PLAN),"price_protocol_sha256":sha256_hex(PRICE),
        "repair_sha256":sha256_hex(REPAIR),"frontier_sha256":sha256_hex(FRONTIER),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,"class_bills":classes,
        "fanout":CHILDREN,"parent_bytes":bytes(CHILDREN),"next_bytes":bytes(CHILDREN+1),
        "star_inputs":planes::star_inputs(),"results":results})
    );
}
