//! Price a reversible cold projection without changing the hot record.
#[path = "recompose/archive.rs"]
mod archive;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "toll/pressure.rs"]
mod pressure;
#[path = "recompose/refresh.rs"]
mod refresh;

use pressure::{DAY, WEEK};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/recompose-protocol.md");
const TOLL: &[u8] = include_bytes!("../../../docs/research/toll-protocol.md");
const BOBBIN: &[u8] = include_bytes!("../../../docs/research/bobbin-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");

#[test]
fn whole_service_in_both_directions() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    assert_eq!(DAY, ledger::RECEIPT_CHECKS * 86_400);
    let mut results = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let variants = [104, 96, 88, 80].map(|width| {
            let (steady, lines) = archive::split(&p, &f, width);
            json!({"capsule_bytes":width,"steady":steady,"refresh":refresh::report(&f,&lines)})
        });
        let joined = archive::joined(&p, &f);
        if pb == 2 {
            assert_eq!(
                variants[0]["steady"]["packed_no_clock"]["peak_bps"],
                7_857_642_140u64
            );
            assert_eq!(joined["aligned_128"]["base_bps"], 7_894_820_443u64);
            let old = &variants[0]["steady"];
            let slim = &variants[2]["steady"];
            assert_eq!(old["exposed_plus_direct"]["fits"], 0);
            assert!(slim["exposed_plus_direct"]["fits"].as_u64().unwrap() > 0);
            assert_eq!(slim["two_exposed"]["fits"], 0);
            assert_eq!(variants[2]["refresh"]["offline_four"]["fits"], true);
            assert_eq!(variants[2]["refresh"]["offline"]["fits"], false);
            assert_eq!(variants[3]["refresh"]["offline"]["fits"], true);
            for row in &variants {
                for d in 0..=1 {
                    assert_eq!(row["refresh"]["adaptive"][d]["full"]["fits"], false);
                }
            }
        }
        results.push(json!({"control":f.report,"pressure":pressure::report(f.n),
            "joined":joined,"variants":variants}));
    }
    println!(
        "\nQOREDB_RECOMPOSE {}",
        json!({"schema":"qoredb-goals/recompose/v1",
        "protocol_sha256":sha256_hex(PLAN),"toll_protocol_sha256":sha256_hex(TOLL),
        "bobbin_protocol_sha256":sha256_hex(BOBBIN),"repair_sha256":sha256_hex(REPAIR),
        "frontier_sha256":sha256_hex(FRONTIER),"synthetic":true,"hardware_timing":false,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "day":DAY,"week":WEEK,"star_inputs":planes::star_inputs(),"results":results})
    );
}
