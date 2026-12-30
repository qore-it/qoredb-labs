//! Scattered cold changes compete for the same service as the reads.
#[path = "keyspace_price/gaps.rs"]
mod gaps;
#[path = "folio_price/ledger.rs"]
mod ledger;
#[path = "keyspace_price/packing.rs"]
mod packing;

use ledger::{BodyMode, PPM, Params, RECEIPT_CHECKS, SCALE, SECTOR_BYTES, bill_coeffs, bill_fits};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const PLAN: &[u8] = include_bytes!("../../../docs/research/keyspace-protocol.md");
const JOINT: &[u8] = include_bytes!("../../../docs/research/second-growth-protocol.md");
const CLOCK: &[u8] = include_bytes!("../../../docs/research/clock-page-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/repair-plan.json");
const FRONTIER: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const DAY: u128 = 86_400 * RECEIPT_CHECKS;
const WEEK: u128 = 7 * DAY;
const SLOT: u128 = 128;

// Keep the exact Folio fraction to the final comparison. Even if only
// six cohorts are now cold, return the cost of writing all seven.
fn charge(bill: u128, pages: u128, granule: u128) -> u128 {
    let week_secs = 7 * 86_400;
    assert_eq!(SCALE % (3 * week_secs), 0);
    let factor = 14 * (SCALE / (3 * week_secs));
    bill - factor * WEEK * SLOT + factor * pages * granule
}

fn thresholds(cap: u128, bill: u128, pages: u128) -> Value {
    let scaled = cap * SCALE;
    let grant = scaled - charge(bill, 0, 0);
    let byte = charge(bill, 1, 1) - charge(bill, 0, 0);
    let size = grant / (pages * byte);
    let count = grant / (SECTOR_BYTES * byte);
    assert!(charge(bill, pages, size) <= scaled);
    assert!(charge(bill, pages, size + 1) > scaled);
    assert!(charge(bill, count, SECTOR_BYTES) <= scaled);
    assert!(charge(bill, count + 1, SECTOR_BYTES) > scaled);
    let rate = |g| charge(bill, pages, g).div_ceil(SCALE);
    json!({"pages":pages,"max_bytes_per_output":size,
        "max_512_outputs_per_week":count,"last_fit_bps":rate(size),
        "first_miss_bps":rate(size+1),"sector_bps":rate(SECTOR_BYTES),
        "hypothetical_128_bps":rate(128),"hypothetical_256_bps":rate(256),
        "over_bps":rate(SECTOR_BYTES).saturating_sub(cap)})
}

// Removing all fresh lookups can change the best placement. Allow
// another choice before the loss; waive link limits and page-map costs.
fn free_checks(p: &Params, pb: u128) -> Value {
    let cap = p.shared_cap_bps(pb);
    let mut best = (u128::MAX, 0, 0);
    let mut fits = 0;
    for points in 1..=31 {
        for receipts in 1..=31 {
            let worst = (0..5)
                .map(|class| {
                    let bill = bill_coeffs(p, pb, points, receipts, class, BodyMode::Cyclic, 3);
                    let hit = ledger::mask_has(receipts, class);
                    let credit = ledger::retry_read_bps(hit) * SCALE;
                    assert_eq!(bill.numerator_at(PPM) % PPM, 0);
                    bill.numerator_at(PPM) / PPM - credit
                })
                .max()
                .unwrap();
            best = best.min((worst, points, receipts));
            fits += usize::from(charge(worst, 5 * DAY + 1, 512) <= cap * SCALE);
        }
    }
    let (base, points, receipts) = best;
    assert_eq!(fits, if pb == 2 { 0 } else { 961 });
    assert_eq!((points, receipts), (31, 31));
    if pb == 2 {
        assert_eq!(
            charge(base, 5 * DAY + 1, 512).div_ceil(SCALE),
            8_000_792_806
        );
    }
    // Optimistically add only one direct navigation read and a single
    // monthly audit of one extra 512 B page per complete 24-version key.
    let nav = p.old_frames(pb) * 901 / 24 * 512;
    let with_nav = base + ledger::POINT_ANSWERS * 512 * SCALE + nav * (SCALE / p.audit_seconds);
    json!({"point_mask":points,"receipt_mask":receipts,"placements":961,"fits":fits,
        "best_peak_without_growth_bps":base.div_ceil(SCALE),
        "isolated":thresholds(cap,base,6*DAY),
        "many_seeds":thresholds(cap,base,5*DAY+1),
        "many_seeds_direct_clock_audit":thresholds(cap,with_nav,5*DAY+1)})
}

fn price(p: &Params, pb: u128) -> Value {
    let cap = p.shared_cap_bps(pb);
    let old = p.old_frames(pb) * 1801;
    let placement = |class| {
        let b = bill_coeffs(p, pb, 15, 16, class, BodyMode::Cyclic, 3);
        assert!(bill_fits(&b, PPM, cap));
        assert_eq!(b.numerator_at(PPM) % PPM, 0);
        let link = ledger::link_terms(p, pb, 15, 16, class);
        let link_max = ledger::max_link_numerator(&link, PPM).div_ceil(PPM * ledger::LINK_SCALE);
        assert!(link_max <= p.link_cap_bps(pb));
        let aligned = bill_coeffs(p, pb, 15, 16, class, BodyMode::Aligned, 3);
        let q = ledger::first_affordable_ppm(&b, cap, PPM).unwrap();
        assert!(!bill_fits(&b, q - 1, cap));
        let base = b.numerator_at(PPM) / PPM;
        assert!(aligned.numerator_at(PPM) >= base * PPM);
        let zero_checks = base - ledger::retry_read_bps(class == 4) * SCALE;
        let temporal = base + ledger::POINT_ANSWERS * SECTOR_BYTES * SCALE;
        let isolated = 6 * DAY;
        let many_seeds = 5 * DAY + 1;
        if pb == 2 {
            assert!(charge(base, isolated, 512) > cap * SCALE);
            if class == 0 {
                assert_eq!(base.div_ceil(SCALE), 7_894_820_443);
                assert!(charge(zero_checks, many_seeds, 512) > cap * SCALE);
            }
        }
        json!({"base_bps":base.div_ceil(SCALE),"link_control_bps":link_max,
            "receipt_credit_bps":ledger::retry_read_bps(class==4),
            "control_occupancy_ppm":q,"per_search_without_growth":(cap-base.div_ceil(SCALE))/p.search_qps,
            "isolated":thresholds(cap,base,isolated),
            "isolated_and_direct_clock":thresholds(cap,temporal,isolated),
            "isolated_free_checks":thresholds(cap,zero_checks,isolated),
            "many_seeds":thresholds(cap,base,many_seeds),
            "many_seeds_free_checks":thresholds(cap,zero_checks,many_seeds)})
    };
    let required = p.unit_bytes / p.unit_seconds;
    let (transferred, cold, home, _) = ledger::urgent_450gb(p, pb);
    assert!(cold && !home);
    json!({"pb":pb,"cap_bps":cap,"old":old,"packing":gaps::envelope(old),
        "free_checks_all_masks":free_checks(p,pb),
        "urgent_required":required,"control_replacement_writes_bps":transferred,
        "point_loss":placement(0),"receipt_loss":placement(4)})
}

#[test]
fn ordered_leaf_cost_with_free_boundary_choice() {
    let params = Params::from_plans(REPAIR, FRONTIER);
    let rows = params
        .sizes_pb
        .iter()
        .map(|&pb| price(&params, pb))
        .collect::<Vec<_>>();
    let summary = json!({"schema":"qoredb-goals/keyspace-price/v1",
        "protocol_sha256":sha256_hex(PLAN),"joint_protocol_sha256":sha256_hex(JOINT),
        "clock_protocol_sha256":sha256_hex(CLOCK),"synthetic":true,
        "hardware_timing":false,"qualification_evidence":false,"promotion":false,
        "deployment_authorized":false,"day":DAY,"week":WEEK,"rows":rows,
        "gaps":gaps::verify(),"schedules":packing::compare()});
    println!("\nQOREDB_KEYSPACE_PRICE {summary}");
}
