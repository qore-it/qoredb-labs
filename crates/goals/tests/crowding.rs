//! A page can be mixed only while two heavy owners still fit.
#[path = "crowding/bill.rs"]
mod bill;
#[path = "crowding/finite.rs"]
mod finite;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "crowding/trace.rs"]
mod trace;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/crowding-protocol.md");
const INLAY: &[u8] = include_bytes!("../../../docs/research/inlay-protocol.md");
const TAPE: &[u8] = include_bytes!("../../../docs/research/recompose-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;

#[test]
fn shared_outputs_with_bounded_live_coverage() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut panels = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let prices = bill::Prices::new(&p, &f);
        let rows = [21, 28].map(|slots| {
            let trace = trace::Trace::new(f.n, slots);
            prices.report(&trace)
        });
        let sweep = (21..=32)
            .map(|slots| {
                let trace = trace::Trace::new(f.n, slots);
                prices.width(&trace)
            })
            .collect::<Vec<_>>();
        if pb == 2 {
            assert_eq!(rows[0]["dense"]["exposed"]["bps"], 7_872_594_610u64);
            assert_eq!(rows[0]["dense"]["two_direct"]["bps"], 7_948_157_357u64);
            let cap = (f.cap / planes::UNIT) as u64;
            let thin = &rows[1]["dense"];
            assert!(thin["linked"]["bps"].as_u64().unwrap() < cap);
            assert!(thin["three_direct_bps"].as_u64().unwrap() > cap);
            assert!(thin["three_direct_separate_bps"].as_u64().unwrap() < cap);
            for row in &rows {
                for name in ["fixed", "feedback"] {
                    assert!(row[name]["separate"]["bps"].as_u64().unwrap() > cap);
                }
            }
            assert!(
                sweep
                    .iter()
                    .all(|r| r["separate_feedback_bps"].as_u64().unwrap() > cap)
            );
        }
        panels.push(json!({"control":f.report,"rows":rows,"capacity_sensitivity":sweep}));
    }
    println!(
        "\nQOREDB_CROWDING {}",
        json!({"schema":"qoredb-goals/crowding/v1",
        "protocol_sha256":sha256_hex(PLAN),"inlay_protocol_sha256":sha256_hex(INLAY),
        "recompose_protocol_sha256":sha256_hex(TAPE),"repair_sha256":sha256_hex(REPAIR),
        "frontier_sha256":sha256_hex(FRONTIER),"synthetic":true,"hardware_timing":false,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "day":DAY,"week":WEEK,"star_inputs":planes::star_inputs(),"panels":panels,
        "finite":finite::verify()})
    );
}
