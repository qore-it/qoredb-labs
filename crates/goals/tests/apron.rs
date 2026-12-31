//! Single membership pivots, publication frequency and online placement.
#[path = "shoal_price/area.rs"]
mod area;
#[path = "apron/bill.rs"]
mod bill;
#[path = "thimble/cost.rs"]
mod cost;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "apron/lintel.rs"]
mod lintel;
#[path = "apron/lintel_finite.rs"]
mod lintel_finite;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "fret/population.rs"]
mod population;
#[path = "apron/rake.rs"]
mod rake;
#[path = "apron/rake_finite.rs"]
mod rake_finite;
#[path = "apron/shuffles.rs"]
mod shuffles;
#[path = "pitch/spacing.rs"]
mod spacing;
#[path = "apron/tiers.rs"]
mod tiers;
#[path = "apron/traffic.rs"]
mod traffic;

use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const TENON: &[u8] = include_bytes!("../../../docs/research/tenon-protocol.md");
const LINTEL: &[u8] = include_bytes!("../../../docs/research/lintel-protocol.md");
const RAKE: &[u8] = include_bytes!("../../../docs/research/rake-protocol.md");
const APRON: &[u8] = include_bytes!("../../../docs/research/apron-protocol.md");
const FRET: &[u8] = include_bytes!("../../../docs/research/fret-protocol.md");
const NOTCH: &[u8] = include_bytes!("../../../docs/research/notch-protocol.md");

fn emit(name: &str, plan: &[u8], mut body: Value) {
    body["schema"] = json!(format!("qoredb-goals/{}/v1", name.to_ascii_lowercase()));
    body["protocol_sha256"] = json!(sha256_hex(plan));
    body["tenon_protocol_sha256"] = json!(sha256_hex(TENON));
    body["day"] = json!(DAY);
    body["week"] = json!(WEEK);
    body["synthetic"] = json!(true);
    for key in [
        "hardware_timing",
        "qualification_evidence",
        "promotion",
        "deployment_authorized",
    ] {
        body[key] = json!(false);
    }
    println!("\nQOREDB_{name} {body}");
}

#[test]
fn pivot_service() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let (rounds, proof) = rake::grid();
    let proof_id = sha256_hex(&serde_json::to_vec(&proof).unwrap());
    emit(
        "RAKE",
        RAKE,
        json!({"proof":proof,"proof_sha256":proof_id,"finite":rake_finite::verify()}),
    );
    let mut panels = vec![];
    let mut route = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let prices = cost::Prices::new(&p, &f);
        let frames = population::grid(f.n);
        let id = population::pin(&frames);
        let (rows, evidence) = lintel::grid(f.n, &frames);
        let (price, winners) = bill::grid(&prices, &rows, &rounds);
        let geometry = |h, b, d| {
            rows.iter()
                .find(|r| r.frame.g.h == h && r.frame.g.b == b && r.frame.g.d == d)
                .copied()
                .unwrap()
        };
        let fixed = bill::Duty::new(geometry(32, 29, 2), &rounds[25], 48);
        let main = winners
            .first()
            .copied()
            .unwrap_or_else(|| bill::Duty::new(geometry(30, 39, 2), &rounds[35], 48));
        let assignments = [fixed, main].map(|t| tiers::report(&p, &f, &prices, t));
        let pilot = frames
            .iter()
            .find(|r| r.g.h == 32 && r.g.b == 29 && r.g.d == 2)
            .unwrap();
        assert_eq!(pilot.g.suffix(), 12);
        route.push(json!({"pb":pb,"old_names":f.n,"grid":id,"advice":evidence,"fret_control":pilot.report()}));
        panels.push(
            json!({"control":f.report,"grid":id,"clock_bps":cost::rate(prices.nav),
            "advice_sha256":evidence["advice_sha256"],"control_prices":prices.controls(&p,&f),
            "pitch_grid_sha256":sha256_hex(&spacing::grid(f.n)),"price":price,"assignments":assignments}),
        );
    }
    emit(
        "LINTEL",
        LINTEL,
        json!({"rows":route,"fret_protocol_sha256":sha256_hex(FRET),
        "construction":spacing::check_small(),"fret_arithmetic":population::arithmetic(),
        "finite":lintel_finite::verify(),"shuffles":shuffles::verify()}),
    );
    emit(
        "APRON",
        APRON,
        json!({"panels":panels,"rake_proof_sha256":proof_id,
        "notch_protocol_sha256":sha256_hex(NOTCH),"lintel_protocol_sha256":sha256_hex(LINTEL),
        "rake_protocol_sha256":sha256_hex(RAKE),"fret_protocol_sha256":sha256_hex(FRET),
        "repair_sha256":sha256_hex(REPAIR),"frontier_sha256":sha256_hex(FRONTIER),
        "star_inputs":planes::star_inputs()}),
    );
}
