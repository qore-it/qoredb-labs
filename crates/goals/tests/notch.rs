//! Prefix factoring changes both physical isolation and address information.
#[path = "notch/charges.rs"]
mod charges;
#[path = "thimble/cost.rs"]
mod cost;
#[path = "fret/finite.rs"]
mod finite;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "fret/population.rs"]
mod population;
#[path = "notch/screen.rs"]
mod screen;
#[path = "pitch/spacing.rs"]
mod spacing;
#[path = "notch/transfer.rs"]
mod transfer;
#[path = "notch/welt.rs"]
mod welt;
#[path = "notch/welt_finite.rs"]
mod welt_finite;

use population::{Geometry, Panel};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;
const FRET: &[u8] = include_bytes!("../../../docs/research/fret-protocol.md");
const PLAN: &[u8] = include_bytes!("../../../docs/research/notch-protocol.md");
const HEDDLE: &[u8] = include_bytes!("../../../docs/research/heddle-protocol.md");
const SPOOL: &[u8] = include_bytes!("../../../docs/research/spool-protocol.md");
const PITCH: &[u8] = include_bytes!("../../../docs/research/pitch-protocol.md");
const THIMBLE: &[u8] = include_bytes!("../../../docs/research/thimble-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const WELT: &[u8] = include_bytes!("../../../docs/research/welt-protocol.md");

#[test]
fn prefix_renewal_under_skew() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut populations = vec![];
    let mut lower = vec![];
    let mut panels = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let prices = cost::Prices::new(&p, &f);
        let rows = population::grid(f.n);
        assert_eq!(rows.len(), 23_790);
        let id = population::pin(&rows);
        lower.push(
            json!({"pb":pb,"control":f.report,"grid":id,"screen":welt::report(&prices,&rows)}),
        );
        let prior = sha256_hex(&spacing::grid(f.n));
        let examples = [
            (0, 8, 2),
            (32, 8, 2),
            (0, 20, 2),
            (24, 28, 2),
            (32, 28, 2),
            (36, 28, 2),
            (40, 28, 2),
            (64, 28, 2),
        ]
        .map(|(h, b, d)| Panel::new(f.n, Geometry { h, b, d }).report());
        let scenarios = rows.iter().map(|p| p.scenarios()).sum::<u128>();
        let (grid, top) = screen::grid(&prices, &rows);
        let witnesses = top
            .iter()
            .map(|t| t.shape.frame.report())
            .collect::<Vec<_>>();
        let winners = top
            .into_iter()
            .map(|t| charges::describe(&prices, &p, &f, t))
            .collect::<Vec<_>>();
        populations.push(json!({"pb":pb,"old_names":f.n,"grid":id,"geometries":rows.len(),
            "distributions":scenarios,"pitch_grid_sha256":prior,"examples":examples,"witnesses":witnesses}));
        panels.push(
            json!({"control":f.report,"grid":id,"pitch_grid_sha256":prior,
            "control_prices":prices.controls(&p,&f),"screen":grid,"winners":winners,
            "examples":charges::examples(&prices,&p,&f)}),
        );
    }
    println!(
        "\nQOREDB_WELT {}",
        json!({"schema":"qoredb-goals/welt/v1","protocol_sha256":sha256_hex(WELT),
        "fret_protocol_sha256":sha256_hex(FRET),"heddle_protocol_sha256":sha256_hex(HEDDLE),
        "notch_protocol_sha256":sha256_hex(PLAN),"day":DAY,"week":WEEK,"panels":lower,"finite":welt_finite::verify(),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,"promotion":false,
        "deployment_authorized":false})
    );
    println!(
        "\nQOREDB_FRET {}",
        json!({"schema":"qoredb-goals/fret/v1","protocol_sha256":sha256_hex(FRET),
        "pitch_protocol_sha256":sha256_hex(PITCH),"spool_protocol_sha256":sha256_hex(SPOOL),
        "day":DAY,"week":WEEK,"rows":populations,"finite":finite::verify(),"construction":spacing::check_small(),
        "arithmetic":population::arithmetic(),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,"promotion":false,
        "deployment_authorized":false})
    );
    println!(
        "\nQOREDB_NOTCH {}",
        json!({"schema":"qoredb-goals/notch/v1","protocol_sha256":sha256_hex(PLAN),
        "fret_protocol_sha256":sha256_hex(FRET),"heddle_protocol_sha256":sha256_hex(HEDDLE),
        "spool_protocol_sha256":sha256_hex(SPOOL),"thimble_protocol_sha256":sha256_hex(THIMBLE),
        "repair_sha256":sha256_hex(REPAIR),"frontier_sha256":sha256_hex(FRONTIER),
        "day":DAY,"week":WEEK,"panels":panels,"star_inputs":planes::star_inputs(),
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,"promotion":false,
        "deployment_authorized":false})
    );
}
