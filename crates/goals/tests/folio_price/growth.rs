//! Offline, pooled weekly receipt compaction. Start with nothing charged
//! and let new arrivals go straight into the chosen output partition.
use crate::{FRONTIER_PLAN, REPAIR_PLAN, ledger::*};
use qoredb_goals::canonical::sha256_hex;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/folio-growth-protocol.md");
const DAYS: usize = 7;
const EXTRA: u128 = RECEIPT_CHECKS * SECTOR_BYTES;
const REWRITE_THIRDS: u128 = 14 * 128 * RECEIPT_CHECKS;
type Partition = Vec<u8>;
// (extra run-days of reads, old cohorts rewritten)
type Price = (u8, u8);
type Frontier = BTreeSet<Price>;

fn insert(front: &mut Frontier, cost: Price) {
    if front.iter().any(|p| p.0 <= cost.0 && p.1 <= cost.1) {
        return;
    }
    front.retain(|p| p.0 < cost.0 || p.1 < cost.1);
    front.insert(cost);
}

fn labelled(d: usize) -> Vec<Partition> {
    if d == 0 {
        return vec![vec![]];
    }
    let mut out = vec![];
    for parts in labelled(d - 1) {
        for i in 0..=parts.len() {
            let mut v = parts.clone();
            if i == v.len() {
                v.push(0);
            }
            v[i] |= 1 << (d - 1);
            out.push(v);
        }
    }
    out
}

fn sizes(n: u8, limit: u8) -> Vec<Partition> {
    if n == 0 {
        return vec![vec![]];
    }
    let mut out = vec![];
    for largest in 1..=limit.min(n) {
        for mut rest in sizes(n - largest, largest) {
            rest.push(largest);
            out.push(rest);
        }
    }
    out
}

fn distance(a: &[u8], b: &[u8], labels: bool) -> u8 {
    if labels {
        a.iter()
            .filter(|run| !b.contains(run))
            .map(|r| r.count_ones() as u8)
            .sum()
    } else {
        // Keep a largest possible multiset of unchanged sizes. The new
        // cohort and all other old members can fill the remaining bins.
        let mut pool = b.to_vec();
        let mut cost = 0;
        for &width in a {
            if let Some(i) = pool.iter().position(|&s| s == width) {
                pool.swap_remove(i);
            } else {
                cost += width;
            }
        }
        cost
    }
}

fn solve(limit: usize, labels: bool) -> Frontier {
    let mut dp = BTreeMap::from([(vec![], BTreeSet::from([(0u8, 0u8)]))]);
    for day in 1..=DAYS {
        let outputs = if labels {
            labelled(day)
        } else {
            sizes(day as u8, day as u8)
        };
        let mut next = BTreeMap::new();
        for b in outputs.into_iter().filter(|v| v.len() <= limit) {
            let mut front = Frontier::new();
            for (a, prior) in &dp {
                let reads = a.len().saturating_sub(1) as u8;
                let rewrite = distance(a, &b, labels);
                for &(r, w) in prior {
                    insert(&mut front, (r + reads, w + rewrite));
                }
            }
            next.insert(b, front);
        }
        dp = next;
    }
    let mut all = Frontier::new();
    for point in dp.into_values().flatten() {
        insert(&mut all, point);
    }
    all
}

// Compare in units of 1/(3*PPM*DAYS) B/s.
fn weekly((reads, rewrites): Price, skip: u128) -> u128 {
    3 * u128::from(reads) * EXTRA * (PPM - skip) + u128::from(rewrites) * REWRITE_THIRDS * PPM
}

#[test]
fn weekly_negative_coverage_or_rewrite() {
    let params = Params::from_plans(REPAIR_PLAN, FRONTIER_PLAN);
    let baseline = bill_coeffs(&params, 2, 15, 16, 0, BodyMode::Cyclic, 3);
    let spare = params.shared_cap_bps(2) * SCALE * PPM - baseline.numerator_at(PPM);
    let units = 3 * PPM * DAYS as u128;
    assert_eq!(spare / (SCALE * PPM), 105_179_557);
    let mut rows = vec![];
    let mut combined = Frontier::new();
    assert_eq!(labelled(DAYS).len(), 877);
    assert_eq!(sizes(7, 7).len(), 15);
    for limit in 1..=DAYS {
        let front = solve(limit, true);
        assert_eq!(front, solve(limit, false));
        if limit == 2 {
            assert_eq!(front.iter().map(|v| v.1).min(), Some(7));
        }
        let minimum = front.iter().copied().map(|p| weekly(p, 0)).min().unwrap();
        rows.push(json!({"limit":limit,"pareto":front,"least_extra_bps":minimum.div_ceil(units)}));
        combined = front;
    }
    let cheapest = |skip| {
        combined
            .iter()
            .copied()
            .map(|p| (weekly(p, skip), p))
            .min()
            .unwrap()
    };
    let feasible = |skip| cheapest(skip).0 * SCALE <= spare * (3 * DAYS as u128);
    assert!(!feasible(0) && feasible(PPM));
    let (mut lo, mut hi) = (0, PPM);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if feasible(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    assert!(feasible(hi) && !feasible(hi - 1));
    let (cost, witness) = cheapest(0);
    let relief = cheapest(hi);
    println!(
        "\nQOREDB_FOLIO_GROWTH {}",
        json!({
            "schema":"qoredb-goals/folio-growth/v1","protocol_sha256":sha256_hex(PLAN),
            "base_protocol_sha256":sha256_hex(crate::PROTOCOL),
            "synthetic":true,"hardware_timing":false,"promotion":false,
            "deployment_authorized":false,"qualification_evidence":false,
            "daily_receipts":RECEIPT_CHECKS*86400,"days":DAYS,"weekly_pool_bps_floor":spare/(SCALE*PPM),
            "labelled_end_states":877,"size_end_states":15,"fronts":rows,
            "optimal_no_relief":witness,"minimum_extra_bps":cost.div_ceil(units),
            "deficit_bps":(cost*SCALE-spare*3*DAYS as u128).div_ceil(units*SCALE),
            "least_skip_ppm":hi,"at_threshold":relief.1,"threshold_bps":relief.0.div_ceil(units),
            "previous_bps":cheapest(lo).0.div_ceil(units)
        })
    );
}
