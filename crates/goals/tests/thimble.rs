//! A slot-sized change still has to fund the partially filled index.
#[path = "cleft/advice.rs"]
mod advice;
#[path = "thimble/cost.rs"]
mod cost;
#[path = "clamp/joint.rs"]
mod joint;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "thimble/panel.rs"]
mod panel;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "pitch/spacing.rs"]
mod spacing;
#[path = "thimble/touches.rs"]
mod touches;

use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/thimble-protocol.md");
const SHUTTLE: &[u8] = include_bytes!("../../../docs/research/shuttle-protocol.md");
const CLEFT: &[u8] = include_bytes!("../../../docs/research/cleft-protocol.md");
const PITCH: &[u8] = include_bytes!("../../../docs/research/pitch-protocol.md");
const BALLAST: &[u8] = include_bytes!("../../../docs/research/ballast-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;

#[test]
fn routing_and_work_on_one_history() {
    let plan = include_bytes!("../../../docs/research/clamp-protocol.md");
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut panels = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let prices = cost::Prices::new(&p, &f);
        panels.push(json!({"control":f.report,
            "grid_sha256":sha256_hex(&spacing::grid(f.n)),"joint":joint::report(&prices)}));
    }
    println!(
        "\nQOREDB_CLAMP {}",
        json!({"schema":"qoredb-goals/clamp/v1",
        "protocol_sha256":sha256_hex(plan),"thimble_protocol_sha256":sha256_hex(PLAN),
        "pitch_protocol_sha256":sha256_hex(PITCH),"cleft_protocol_sha256":sha256_hex(CLEFT),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,
        "week":WEEK,"day":DAY,"panels":panels,"finite":joint::small()})
    );
}

#[test]
fn slot_changes_and_capacity_in_one_week() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut panels = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let prices = cost::Prices::new(&p, &f);
        let reference = prices.controls(&p, &f);
        let panel = panel::panel(&prices, &p, &f);
        panels.push(json!({"control":f.report,"control_prices":reference,
            "grid_sha256":sha256_hex(&spacing::grid(f.n)),"prices":panel}));
    }
    println!(
        "\nQOREDB_THIMBLE {}",
        json!({"schema":"qoredb-goals/thimble/v1",
        "protocol_sha256":sha256_hex(PLAN),"shuttle_protocol_sha256":sha256_hex(SHUTTLE),
        "pitch_protocol_sha256":sha256_hex(PITCH),"cleft_protocol_sha256":sha256_hex(CLEFT),
        "ballast_protocol_sha256":sha256_hex(BALLAST),"repair_sha256":sha256_hex(REPAIR),
        "frontier_sha256":sha256_hex(FRONTIER),"synthetic":true,"hardware_timing":false,
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
        "day":DAY,"week":WEEK,"star_inputs":planes::star_inputs(),"panels":panels,
        "construction":spacing::check_small(),"alignment":touches::verify(p.old_frames(2)*1801)})
    );
}
