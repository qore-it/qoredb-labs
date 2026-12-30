//! A second destination can be occupied by other indispensable decisions.
#[path = "ballast/dense.rs"]
mod dense;
#[path = "ballast/finite.rs"]
mod finite;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "folio_pilot/logs.rs"]
mod logs;
#[path = "slot_price/planes.rs"]
mod planes;
#[path = "vise/pressure.rs"]
mod pressure;
#[path = "ballast/saturation.rs"]
mod saturation;
#[path = "ballast/screen.rs"]
mod screen;

use qoredb_goals::canonical::sha256_hex;
use saturation::Load;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/ballast-protocol.md");
const RIVET: &[u8] = include_bytes!("../../../docs/research/rivet-protocol.md");
const VISE: &[u8] = include_bytes!("../../../docs/research/vise-protocol.md");
const CONTROL: &[u8] = include_bytes!("../../../docs/research/crowding-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * ledger::RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;

#[test]
fn forced_growth_and_reverse_duty() {
    let p = ledger::Params::from_plans(REPAIR, FRONTIER);
    let mut panels = vec![];
    for &pb in &p.sizes_pb {
        let f = planes::fixed(&p, pb);
        let prices = screen::Prices::new(&p, &f);
        let cases = [28, 36].map(|b| {
            let v = pressure::panel(f.n, b);
            let dense = [88, 96].map(|w| dense::price(&p, &f, b, w, &v));
            let rows = prices.challenge(f.n, b);
            let full = Load::new(f.n, b, b - 1, true);
            let majority = Load::new(f.n, b, b / 2 + 1, true);
            for l in [full, majority] {
                assert!(512 * (l.stock + 2) + 88 * f.n <= 144 * f.n + 512);
            }
            if pb == 2 && b == 28 {
                assert_eq!(dense[0]["paired"]["bps"], 7_922_685_040u64);
                assert_eq!(dense[0]["three_direct"]["bps"], 8_000_426_735u64);
                assert_eq!(dense[0]["two_exposed"]["bps"], 8_048_196_054u64);
            }
            let below = |v: &serde_json::Value| v.as_u64().unwrap() <= p.shared_cap_bps(pb) as u64;
            let first = &rows["first_majority"];
            let packed = &rows["full_two_scopes"];
            assert_eq!(below(&first["bps"]), pb == 10);
            assert_eq!(below(&packed["total_if_no_reuse_bps"]), pb == 10);
            if pb == 2 && b == 36 {
                assert!(below(&packed["service"]["bps"]) && below(&first["no_clock_bps"]));
                assert!(!below(&first["perfect_stock_bps"]));
                assert!(
                    below(&dense[0]["paired"]["bps"]) && !below(&dense[0]["two_exposed"]["bps"])
                );
                assert!(below(&dense[1]["plus_directory"]["bps"]));
                for row in &dense {
                    assert!(!below(&row["directory_full_sidecar_one_percent"]["bps"]));
                }
            }
            json!({"saturation":rows,"fixed_full":prices.fixed_codes(&p,&f,full),
                "fixed_majority":prices.fixed_codes(&p,&f,majority),
                "vise":prices.pressure(f.n,b,&v),"dense":dense})
        });
        panels.push(json!({"control":f.report,"cases":cases,"widths":prices.widths(f.n)}));
    }
    println!(
        "\nQOREDB_BALLAST {}",
        json!({"schema":"qoredb-goals/ballast/v1","protocol_sha256":sha256_hex(PLAN),
            "rivet_protocol_sha256":sha256_hex(RIVET),"vise_protocol_sha256":sha256_hex(VISE),
            "crowding_protocol_sha256":sha256_hex(CONTROL),"repair_sha256":sha256_hex(REPAIR),
            "frontier_sha256":sha256_hex(FRONTIER),"synthetic":true,"hardware_timing":false,
            "qualification_evidence":false,"promotion":false,"deployment_authorized":false,
            "week":WEEK,"day":DAY,"star_inputs":planes::star_inputs(),"panels":panels,
            "checks":saturation::controls(),"paired_losses":dense::pairs(),"finite":finite::verify()})
    );
}
