//! Transfer, residence and routing costs for the same coalescing policy.
#[path = "shoal_price/adaptive.rs"]
mod adaptive;
#[path = "shoal_price/area.rs"]
mod area;
#[path = "shoal_price/finite.rs"]
mod finite;
#[path = "shoal_price/game.rs"]
mod game;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "shoal_price/memory.rs"]
mod memory;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "shoal_price/price.rs"]
mod price;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/shoal-protocol.md");
const CAUSAL: &[u8] = include_bytes!("../../../docs/research/thinnest-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;
const SLOTS: u128 = 21;
const RAM: u128 = 2_048_000_000_000;

#[test]
fn dispersed_names_require_paid_waiting() {
    let small = finite::verify();
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let rows = p
        .sizes_pb
        .iter()
        .map(|&pb| price::report(&p, pb))
        .collect::<Vec<_>>();
    let two = &rows[0];
    assert_eq!(two["control"]["pb"], 2);
    assert_eq!(two["map"]["best_mixed_lower_bytes"], 2_109_167_909_334u64);
    assert_eq!(two["rows"][0]["min_homes"], 7_640_827_620u64);
    assert_eq!(two["rows"][0]["direct"]["not_excluded"], true);
    assert_eq!(two["rows"][0]["drain"]["not_excluded"], false);
    assert_eq!(two["limits"]["direct"]["max_pages"], 19_432_699_007u64);
    assert_eq!(two["feedback"]["limits"]["direct"]["required_width"], 5);
    assert_eq!(two["feedback"]["limits"]["exposed"]["required_width"], 7);
    for case in two["feedback"]["cases"].as_array().unwrap() {
        if case["d"] == 1 || case["choice_bits"] != 0 {
            assert!(case["excluded_by_memory"] == true || case["direct"]["not_excluded"] == false);
        }
    }
    println!(
        "\nQOREDB_SHOAL_PRICE {}",
        json!({"schema":"qoredb-goals/shoal-price/v1",
        "protocol_sha256":sha256_hex(PLAN),"synthetic":true,"hardware_timing":false,
        "promotion":false,"deployment_authorized":false,"qualification_evidence":false,
        "day":DAY,"week":WEEK,"ram":RAM,"cases":rows,"star_inputs":planes::star_inputs(),
        "causal_protocol_sha256":sha256_hex(CAUSAL),"game":game::verify(),"finite":small})
    );
}
