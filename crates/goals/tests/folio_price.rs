//! Synthetic service-ledger screen for the folio protocol.
//! No timing replay, hardware measurement, qualification or deployment claim.

#[path = "folio_price/geometry.rs"]
mod geometry;
#[path = "folio_price/growth.rs"]
mod growth;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "folio_price/report.rs"]
mod report;

use ledger::{
    Bill, BodyMode, OLD_POINT_BPS, P1, PPM, Params, T1, X0, Y0, bill_coeffs, bill_fits,
    first_affordable_ppm, point_sectors, retry_sectors,
};
use qoredb_goals::canonical::sha256_hex;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/folio-protocol.md");
const REPAIR_PLAN: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER_PLAN: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const PROTOCOL_SHA: &str = "2f93645f30d630e6bf4f052950fbe408a2a201fa8ceecf9f97627329ee447f32";
const REPAIR_SHA: &str = "f68c3b835a4b357169b250a3fd9cd6af98999ac55f0da46855b734bc406ff308";
const FRONTIER_SHA: &str = "cacdbb80c7f175fe5985047b741766d0edf7951eb7d8dc7407e072f33b5d81f7";

fn verify_pins() {
    assert_eq!(sha256_hex(PROTOCOL), PROTOCOL_SHA);
    assert_eq!(sha256_hex(REPAIR_PLAN), REPAIR_SHA);
    assert_eq!(sha256_hex(FRONTIER_PLAN), FRONTIER_SHA);
}

#[test]
fn deterministic_folio_price_report() {
    verify_pins();
    let params = Params::from_plans(REPAIR_PLAN, FRONTIER_PLAN);
    let value = report::build(&params, PROTOCOL_SHA, REPAIR_SHA, FRONTIER_SHA);
    assert_eq!(value["schema"], "qoredb-goals/folio-price/v1");
    assert_eq!(value["protocol_sha256"], PROTOCOL_SHA);
    assert_eq!(value["repair_plan_sha256"], REPAIR_SHA);
    assert_eq!(value["frontier_plan_sha256"], FRONTIER_SHA);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["schedule"], false);
    assert_eq!(value["unconditional_pass"], false);
    assert_eq!(value["params"]["g_bps"], 136_020_800);
    assert_eq!(value["params"]["H_bytes"], 11_752_197_120_000u64);
    assert_eq!(value["params"]["F_2pb"], 1_991_360_000u64);
    assert_eq!(value["params"]["F_10pb"], 9_991_360_000u64);
    assert_eq!(value["params"]["V_with_old_point_2pb"], 1_724_706_994u64);
    assert_eq!(value["params"]["V_with_old_point_10pb"], 1_976_597_364u64);
    assert_eq!(
        value["params"]["occupancies_ppm"],
        serde_json::json!([1000000, 900000, 750000])
    );
    assert_eq!(value["geometry"]["pairs_covered"], 120);
    assert_eq!(value["geometry"]["neighbor_partition"], true);
    assert_eq!(value["geometry"]["failure_classes"], 5);
    assert_eq!(value["counts"]["mask_pairs"], 961);
    assert_eq!(value["counts"]["failure_classes"], 5);
    assert_eq!(value["counts"]["class_mask_configs"], 4805);
    assert_eq!(value["counts"]["occupancy_rows"], 115_320);
    assert_eq!(value["counts"]["threshold_configs"], 38_440);
    assert_eq!(value["counts"]["link_cases"], 28_830);
    assert_eq!(value["screens"].as_array().unwrap().len(), 8);
    assert_eq!(value["links"]["misses"], 0);
    assert_eq!(value["urgent"][0]["cold_sufficient"], true);
    assert_eq!(value["urgent"][0]["home_sufficient"], false);
    let line = serde_json::to_string(&value).expect("compact folio price report");
    println!("\nQOREDB_FOLIO_PRICE {line}");
}

#[test]
fn formula_geometry_and_sector_edges() {
    verify_pins();
    let params = Params::from_plans(REPAIR_PLAN, FRONTIER_PLAN);
    assert_eq!(params.base_live_with_old_point(2), 1_724_706_994);
    assert_eq!(params.base_live_with_old_point(10), 1_976_597_364);
    assert_eq!(params.relocation(2), 31_486_297);
    assert_eq!(params.relocation(10), 157_431_482);
    assert_eq!(params.old_frames(2), 1_991_360_000);
    assert_eq!(params.old_frames(10), 9_991_360_000);

    // X+Y at q=1,000,000 is 4,160,896/3 B/frame; at q=1e6 Y=230,528.
    assert_eq!(3 * PPM * X0 + T1, 4_160_896 * PPM);
    assert_eq!(Y0 / PPM, 230_528);
    assert_eq!(3 * P1 + 9 * Y0, 3 * T1);

    let geo = geometry::validate();
    assert_eq!(geo.points, 16);
    assert_eq!(geo.classes, 5);
    assert_eq!(geo.lines_per_class, 4);
    assert_eq!(geo.line_size, 4);
    assert_eq!(geo.pairs_covered, 120);
    assert_eq!(geo.pairs_per_class, [24; 5]);
    assert!(geo.neighbor_partition);

    assert_eq!(point_sectors(BodyMode::Cyclic, true), 5);
    assert_eq!(point_sectors(BodyMode::Cyclic, false), 3);
    assert_eq!(point_sectors(BodyMode::Aligned, true), 9);
    assert_eq!(point_sectors(BodyMode::Aligned, false), 3);
    assert_eq!(retry_sectors(true), 3);
    assert_eq!(retry_sectors(false), 1);

    // A P hit increases the aligned control from 5 to 9 sectors; a P miss
    // leaves both controls at the 3-sector selector/body baseline.
    let bill_cyclic_hit = bill_coeffs(&params, 2, 1, 1, 0, BodyMode::Cyclic, 1);
    let bill_aligned_hit = bill_coeffs(&params, 2, 1, 1, 0, BodyMode::Aligned, 1);
    let diff = bill_aligned_hit.a0 - bill_cyclic_hit.a0;
    let expected = 4 * 200_000 * 512 * ledger::SCALE;
    assert_eq!(diff, expected);
    let bill_cyclic_miss = bill_coeffs(&params, 2, 1, 1, 4, BodyMode::Cyclic, 1);
    let bill_aligned_miss = bill_coeffs(&params, 2, 1, 1, 4, BodyMode::Aligned, 1);
    assert_eq!(bill_cyclic_miss, bill_aligned_miss);
    let extra = bill_cyclic_hit.a0 - bill_cyclic_miss.a0;
    assert!(extra > expected);
    let q = PPM;
    let cap = params.shared_cap_bps(2);
    assert_eq!(
        bill_fits(&bill_cyclic_hit, q, cap),
        bill_cyclic_hit.numerator_at(q) <= cap * ledger::SCALE * q
    );
    assert_eq!(
        params.base_live_with_old_point(2) - OLD_POINT_BPS,
        1_524_706_994
    );
}

#[test]
fn ppm_threshold_and_failed_neighbor_are_exact() {
    verify_pins();
    let params = Params::from_plans(REPAIR_PLAN, FRONTIER_PLAN);
    // Independent synthetic boundaries for both caps and mode choices.
    let cap2 = params.shared_cap_bps(2);
    let cap10 = params.shared_cap_bps(10);
    assert_eq!(cap2, 8_000_000_000);
    assert_eq!(cap10, 40_000_000_000);
    for (pb, cap) in [(2u128, cap2), (10u128, cap10)] {
        for mode in [BodyMode::Cyclic, BodyMode::Aligned] {
            for range_factor in [1u128, 3] {
                for mask_p in [1u8, 16, 31] {
                    for mask_r in [1u8, 16, 31] {
                        for class in [0u8, 2, 4] {
                            let bill: Bill =
                                bill_coeffs(&params, pb, mask_p, mask_r, class, mode, range_factor);
                            if let Some(q) = first_affordable_ppm(&bill, cap, PPM) {
                                assert!(q <= PPM);
                                assert!(bill_fits(&bill, q, cap));
                                assert!(q == 1 || !bill_fits(&bill, q - 1, cap));
                            } else {
                                assert!(!bill_fits(&bill, PPM, cap));
                            }
                        }
                    }
                }
            }
        }
    }
}
