//! Conditional service and membership-route limits at the Ferry witnesses.
#[path = "landing/bill.rs"]
mod bill;
#[path = "ferry/calendar.rs"]
mod calendar;
#[path = "landing/codec.rs"]
mod codec;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "landing/routes.rs"]
mod routes;

use calendar::{DAY, Tile};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/landing-protocol.md");
const FERRY: &[u8] = include_bytes!("../../../docs/research/ferry-protocol.md");
const ROUTE: &[u8] = include_bytes!("../../../docs/research/prefix-route-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const WEEK: u128 = 7 * DAY;

#[test]
fn one_placement_through_the_settlement() {
    let codec = codec::verify();
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let calendars = (0..=5)
        .map(|j| {
            let tile = Tile::new(j);
            let row = &codec["rows"][usize::from(j)];
            assert_eq!(row["j"], j);
            assert_eq!(row["tile"], tile.size as u64);
            assert_eq!(row["slots"], tile.slots as u64);
            assert_eq!(row["day_pages"], tile.pages as u64);
            (tile, calendar::horizons(tile))
        })
        .collect::<Vec<_>>();
    let mut panels = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let exposed = bill::Panel::build(&p, &f, false);
        let direct = bill::Panel::build(&p, &f, true);
        let mut rows = vec![];
        for (tile, h) in &calendars {
            let cert = if pb == 2 { &h.two } else { &h.ten };
            let route = routes::price(cert, *tile);
            let exposed = exposed.price(*tile, &cert.batches, &route.cell_bytes);
            let direct = direct.price(*tile, &cert.batches, &route.cell_bytes);
            let budget = f.cap / planes::UNIT;
            assert_eq!(cert.batches.iter().sum::<usize>() as u128, f.n / DAY);
            if pb == 2 {
                let longest =
                    |v: &serde_json::Value| v["closing_week"]["max_days"].as_u64().unwrap();
                let needed = h.report["two_shortest_max_batch"].as_u64().unwrap();
                assert!(longest(&exposed) < needed && longest(&direct) >= needed);
                assert!(
                    exposed["free_conversion_input"]["max_days"]
                        .as_u64()
                        .unwrap()
                        < needed
                );
                if let Some(need) = h.report["two_shortest_max_batch_one_xor"].as_u64() {
                    assert!(need > longest(&direct));
                }
                assert!(u128::from(exposed["bulk"]["with_clock_bps"].as_u64().unwrap()) < budget);
                assert!(
                    u128::from(direct["witness_week"]["with_clock_bps"].as_u64().unwrap()) > budget
                );
            }
            rows.push(
                json!({"offset":tile.bytes,"calendar_floor_bytes":cert.adaptive_floor().div_ceil(8),
                "route":route.report,"exposed":exposed,"direct":direct}),
            );
        }
        panels.push(json!({"control":f.report,"variants":rows}));
    }
    let schedules = calendars
        .into_iter()
        .map(|(_, h)| h.report)
        .collect::<Vec<_>>();
    println!(
        "\nQOREDB_LANDING {}",
        json!({"schema":"qoredb-goals/landing/v1",
        "protocol_sha256":sha256_hex(PLAN),"ferry_protocol_sha256":sha256_hex(FERRY),
        "repair_sha256":sha256_hex(REPAIR),"frontier_sha256":sha256_hex(FRONTIER),
        "route_protocol_sha256":sha256_hex(ROUTE),"synthetic":true,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,"hardware_timing":false,
        "calendars":schedules,"codec":codec,"star_inputs":planes::star_inputs(),"panels":panels})
    );
}
