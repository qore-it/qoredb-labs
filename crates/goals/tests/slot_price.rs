//! Price detached exact membership and immutable outcome custody once.
#[path = "slot_price/interval.rs"]
mod interval;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "slot_price/lines.rs"]
mod lines;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "slot_price/search.rs"]
mod search;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/slot-protocol.md");
const SPOKE: &[u8] = include_bytes!("../../../docs/research/spoke-protocol.md");
const LINE: &[u8] = include_bytes!("../../../docs/research/line-share-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;

#[test]
fn one_budget_for_two_planes() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut results = vec![];
    for &pb in &p.sizes_pb {
        let fixed = planes::fixed(&p, pb);
        let mut cases = vec![];
        for width in [128, 24, 16] {
            let bound = interval::bound(fixed.n, 512 / width);
            cases.push(search::evaluate(&p, &fixed, &bound, width));
        }
        if pb == 2 {
            let slot = &cases[1]["all"];
            assert_eq!(slot["layouts"], 60_016);
            assert_eq!(slot["ordered"]["peak_bps"], 8_008_130_726u64);
            assert_eq!(slot["ordered"]["fits"], 0);
            assert_eq!(slot["bytes_per_forced_output"]["max"], 489);
            assert_eq!(slot["steady"]["packed"]["layout"][2], "star:10");
            assert_eq!(
                slot["steady"]["extra_hits_10pct"]["layout"][2],
                "triangle:2"
            );
            let update = &slot["isolated_update"];
            assert_eq!(update["max_line_clock"]["max"], 34);
            assert_eq!(update["with_clock_packed_aligned32"]["fits"], 0);
            assert_eq!(update["with_clock"]["peak_bps"], 7_997_292_915u64);
            assert_eq!(cases[2]["all"]["ordered_and_clock"]["fits"], 0);
        }
        results.push(json!({"control":fixed.report,"variants":cases,
            "line_dominance":lines::dominance(&p,&fixed)}));
    }
    println!(
        "\nQOREDB_SLOT_PRICE {}",
        json!({"schema":"qoredb-goals/slot-price/v1",
        "protocol_sha256":sha256_hex(PLAN),"spoke_protocol_sha256":sha256_hex(SPOKE),
        "line_protocol_sha256":sha256_hex(LINE),"line_packing":lines::verify(),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,
        "day":DAY,"week":WEEK,"finite":interval::finite(),
        "star_inputs":planes::star_inputs(),"results":results})
    );
}
