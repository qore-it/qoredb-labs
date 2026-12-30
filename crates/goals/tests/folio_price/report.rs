//! A placement is chosen before loss. Count only those that can pay for
//! every possible failed pair at the same price, including the busiest link.
use crate::{geometry, ledger::*};
use serde_json::{Value, json};

const LOADS: [u128; 3] = [PPM, 900_000, 750_000];

struct Placement {
    p: u8,
    r: u8,
    bills: [Bill; 5],
    links: [LinkTerms; 5],
}

impl Placement {
    fn peak(&self, q: u128) -> u128 {
        self.bills
            .iter()
            .map(|b| b.numerator_at(q))
            .max()
            .unwrap()
            .div_ceil(SCALE * q)
    }
    fn link(&self, q: u128) -> u128 {
        self.links
            .iter()
            .map(|l| max_link_numerator(l, q))
            .max()
            .unwrap()
            .div_ceil(LINK_SCALE * q)
    }
    fn first(&self, cap: u128, link: u128) -> Option<u128> {
        let mut start = 1;
        for bill in &self.bills {
            let q = first_affordable_ppm(bill, cap, PPM)?;
            assert!(bill_fits(bill, q, cap) && (q == 1 || !bill_fits(bill, q - 1, cap)));
            start = start.max(q);
        }
        let fits = |q| self.peak(q) <= cap && self.link(q) <= link;
        if !fits(PPM) {
            return None;
        }
        let mut hi = PPM;
        while start < hi {
            let mid = (start + hi) / 2;
            if fits(mid) {
                hi = mid;
            } else {
                start = mid + 1;
            }
        }
        assert!(fits(start) && (start == 1 || !fits(start - 1)));
        Some(start)
    }
    fn example(&self, cap: u128, link: u128, searches: u128) -> Value {
        let q = self.first(cap, link);
        let residual = cap.checked_sub(self.peak(PPM));
        json!({"p":self.p,"r":self.r,"first_common_ppm":q,
            "threshold_bps":q.map(|x|self.peak(x)),"previous_bps":q.filter(|x|*x>1).map(|x|self.peak(x-1)),
            "full_by_failure_bps":self.bills.map(|b|b.numerator_at(PPM).div_ceil(SCALE*PPM)),
            "peak_bps":LOADS.map(|x|self.peak(x)),"peak_link_bps":LOADS.map(|x|self.link(x)),
            "full_remaining_bps":residual,"full_bytes_per_search":residual.map(|v|v/searches)})
    }
}

#[derive(Default)]
struct Census {
    rows: usize,
    thresholds: usize,
    adjacent: usize,
    link_cases: usize,
    link_misses: usize,
    link_max: u128,
}

fn screen(params: &Params, pb: u128, mode: BodyMode, range: u128, counts: &mut Census) -> Value {
    let cap = params.shared_cap_bps(pb);
    let link = params.link_cap_bps(pb);
    let mut survivors = [0; 3];
    let mut overlap = [0; 3];
    let mut best = [u128::MAX; 3];
    let mut first = None;
    let mut winners = vec![];
    let mut named = vec![];
    for p in 1..=31 {
        for r in 1..=31 {
            let plan = Placement {
                p,
                r,
                bills: std::array::from_fn(|i| bill_coeffs(params, pb, p, r, i as u8, mode, range)),
                links: std::array::from_fn(|i| link_terms(params, pb, p, r, i as u8)),
            };
            for bill in plan.bills {
                counts.thresholds += 1;
                if let Some(q) = first_affordable_ppm(&bill, cap, PPM) {
                    assert!(bill_fits(&bill, q, cap) && !bill_fits(&bill, q - 1, cap));
                    counts.adjacent += 1;
                } else {
                    assert!(!bill_fits(&bill, PPM, cap));
                }
            }
            if let Some(q) = plan.first(cap, link) {
                first = Some(first.map_or(q, |prev: u128| prev.min(q)));
            }
            for (i, q) in LOADS.into_iter().enumerate() {
                counts.rows += 5;
                if mode == BodyMode::Cyclic && range == 1 {
                    for t in &plan.links {
                        let bps = max_link_numerator(t, q).div_ceil(LINK_SCALE * q);
                        counts.link_cases += 1;
                        counts.link_misses += usize::from(bps > link);
                        counts.link_max = counts.link_max.max(bps);
                    }
                }
                let peak = plan.peak(q);
                if peak <= cap && plan.link(q) <= link {
                    survivors[i] += 1;
                    overlap[i] += usize::from(p & r != 0);
                }
                if i == 0 && peak <= best[i] {
                    if peak < best[i] {
                        winners.clear();
                    }
                    winners.push([p, r]);
                }
                best[i] = best[i].min(peak);
            }
            if (p, r) == (31, 31) || (p, r) == (15, 16) {
                named.push(plan.example(cap, link, params.search_qps));
            }
        }
    }
    if pb == 2 && mode == BodyMode::Cyclic && range == 3 {
        assert_eq!(overlap, [0, 0, 0]);
        assert_eq!(survivors, [105, 0, 0]);
        assert_eq!(winners.len(), 5);
        assert!(winners.contains(&[15, 16]));
        assert_eq!(best[0], 7_894_820_443);
        assert_eq!(named[1]["peak_bps"][0], 8_077_635_472u64);
    }
    json!({"pb":pb,"cyclic":mode==BodyMode::Cyclic,"range":range,
        "cap_bps":cap,"link_cap_bps":link,"all_losses_fit":survivors,"of_which_overlapping":overlap,
        "minimum_peak_bps":best,"full_minimizers":winners,"first_common_ppm":first,
        "split":named[0],"shared":named[1]})
}

pub fn build(params: &Params, protocol: &str, repair: &str, frontier: &str) -> Value {
    let geo = geometry::validate();
    let mut counts = Census::default();
    let mut screens = vec![];
    let mut urgent = vec![];
    for &pb in &params.sizes_pb {
        for mode in [BodyMode::Cyclic, BodyMode::Aligned] {
            for range in [1, 3] {
                screens.push(screen(params, pb, mode, range, &mut counts));
            }
        }
        let (rate, cold, home, extra) = urgent_450gb(params, pb);
        assert!(cold && !home);
        urgent.push(
            json!({"pb":pb,"cold_at_full_bps":rate,"cold_sufficient":cold,
            "home_sufficient":home,"home_topup_if_assigned_bps":extra}),
        );
    }
    json!({
        "schema":"qoredb-goals/folio-price/v1","protocol_sha256":protocol,
        "repair_plan_sha256":repair,"frontier_plan_sha256":frontier,
        "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
        "promotion":false,"deployment_authorized":false,"schedule":false,"unconditional_pass":false,
        "params":{"g_bps":params.g,"H_bytes":params.h,"F_2pb":params.old_frames(2),
            "F_10pb":params.old_frames(10),"V_with_old_point_2pb":params.base_live_with_old_point(2),
            "V_with_old_point_10pb":params.base_live_with_old_point(10),"occupancies_ppm":LOADS,
            "point_answers_per_s":POINT_ANSWERS,"receipt_checks_per_s":RECEIPT_CHECKS,
            "range_bps":params.range_bps,"search_qps":params.search_qps,"reserve_percent":params.reserve_percent},
        "geometry":{"pairs_covered":geo.pairs_covered,"failure_classes":geo.classes,
            "neighbor_partition":geo.neighbor_partition},
        "counts":{"mask_pairs":961,"failure_classes":5,"class_mask_configs":4805,"occupancy_rows":counts.rows,
            "threshold_configs":counts.thresholds,"individual_adjacent_verified":counts.adjacent,
            "link_cases":counts.link_cases},
        "screens":screens,"urgent":urgent,"links":{"misses":counts.link_misses,"max_bps":counts.link_max},
        "limits":"Balanced helpers, dense independent bodies, free resident pilots and no search work. Minimum rates are not schedules."
    })
}
