//! Exhaustive small fixed-trace and adaptive schedules.
//!
//! High-load class: each publication of a pending owner with at least one
//! fresh name costs one page and clears all its pending names (at most two).
//! A hot front of H bounds pending names after every action.

use serde_json::{Value, json};
use std::collections::HashMap;

struct Fixed<'a> {
    seq: &'a [usize],
    m: usize,
    h: usize,
    drain: bool,
    memo: HashMap<(usize, Vec<u8>), usize>,
}

impl Fixed<'_> {
    fn solve(&mut self, step: usize, pending: Vec<u8>) -> usize {
        if step == self.seq.len() {
            return if self.drain {
                pending.iter().filter(|&&x| x > 0).count()
            } else {
                0
            };
        }
        let key = (step, pending.clone());
        if let Some(&value) = self.memo.get(&key) {
            return value;
        }
        let owner = self.seq[step];
        let mut after = pending.clone();
        assert!(after[owner] < 2, "at most two arrivals per owner");
        after[owner] += 1;
        let owners: Vec<usize> = (0..self.m).filter(|&i| after[i] > 0).collect();
        let mut best = usize::MAX;
        for mask in 0..1usize << owners.len() {
            let mut next = after.clone();
            for (bit, &index) in owners.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    next[index] = 0;
                }
            }
            let remaining: usize = next.iter().map(|&x| x as usize).sum();
            if remaining > self.h {
                continue;
            }
            let cost = mask.count_ones() as usize;
            best = best.min(cost + self.solve(step + 1, next));
        }
        assert_ne!(best, usize::MAX, "no legal flush leaving pending <= H");
        self.memo.insert(key, best);
        best
    }
}

fn fixed_value(seq: &[usize], m: usize, h: usize, drain: bool) -> usize {
    Fixed {
        seq,
        m,
        h,
        drain,
        memo: HashMap::new(),
    }
    .solve(0, vec![0; m])
}

fn fixed_case(m: usize, r: usize, h: usize) -> Value {
    let seq: Vec<usize> = (0..m).chain(0..r).collect();
    let t = seq.len();
    let free = fixed_value(&seq, m, h, false);
    let drain = fixed_value(&seq, m, h, true);
    let lower = t.saturating_sub(h).saturating_sub(h.min(r));
    let predicted = |drain| crate::trace::fixed(m as u128, r as u128, h as u128, drain) as usize;
    let drain_expected = predicted(true);
    assert!(free >= lower, "fixed trace below offline lower bound");
    assert_eq!(
        free,
        predicted(false),
        "two-cut pressure differs from optimum"
    );
    assert_eq!(drain, drain_expected, "terminal drain exact value");
    assert!(free <= drain, "draining cannot reduce page count");
    json!({
        "m": m, "r": r, "h": h, "t": t,
        "offline": free, "lower": lower,
        "tight": free == lower, "gap": free - lower,
        "drain": drain, "drain_lower": drain_expected,
        "drain_tight": drain == drain_expected
    })
}

pub(super) fn fixed_trace() -> Value {
    let mut exemptions = 0;
    let mut cases = 0u64;
    let mut violations = 0u64;
    let mut tight = 0u64;
    let mut slack = 0u64;
    let mut max_gap = 0usize;
    let mut drain_tight = 0u64;
    let mut drain_violations = 0u64;
    let mut zero_lower = 0u64;
    let mut zero_lower_slack = 0u64;
    let mut tight_example = None;
    let mut slack_example = None;

    for m in 1usize..=5 {
        for r in 0..=m {
            let t = m + r;
            for h in 0..=t {
                for e in 0..=m {
                    let retained = (m - e) as u128;
                    let least = r.saturating_sub(e);
                    for drain in [false, true] {
                        let optimum =
                            crate::trace::fixed(retained, least as u128, h as u128, drain);
                        for left in least..=r.min(m - e) {
                            let seq: Vec<_> = (0..m - e).chain(0..left).collect();
                            let cost = fixed_value(&seq, m - e, h, drain) as u128;
                            assert!(cost >= optimum);
                            if left == least {
                                assert_eq!(cost, optimum);
                            }
                            exemptions += 1;
                        }
                    }
                }
                let row = fixed_case(m, r, h);
                cases += 1;
                let offline = row["offline"].as_u64().unwrap() as usize;
                let lower = row["lower"].as_u64().unwrap() as usize;
                let drain = row["drain"].as_u64().unwrap() as usize;
                let drain_expected = row["drain_lower"].as_u64().unwrap() as usize;
                if offline < lower {
                    violations += 1;
                }
                if drain != drain_expected {
                    drain_violations += 1;
                } else {
                    drain_tight += 1;
                }
                if lower == 0 {
                    zero_lower += 1;
                    if offline > 0 {
                        zero_lower_slack += 1;
                    }
                }
                if offline == lower {
                    tight += 1;
                    if tight_example.is_none() {
                        tight_example = Some(row.clone());
                    }
                } else {
                    slack += 1;
                    max_gap = max_gap.max(offline - lower);
                    if slack_example.is_none() {
                        slack_example = Some(row.clone());
                    }
                }
            }
        }
    }

    assert_eq!(violations, 0, "fixed trace lower bound violations");
    assert_eq!(drain_violations, 0, "terminal drain violations");
    assert!(tight > 0 && slack > 0);
    assert!(zero_lower > 0 && zero_lower_slack > 0);
    assert!(max_gap > 0);

    json!({
        "owners_m": [1, 5],
        "r_range": "0..=m",
        "h_range": "0..=t",
        "cases": cases,
        "two_cut_exact_matches":cases,
        "exemption_comparisons":exemptions,
        "lower_bound": "max(0,t-h-min(h,r))",
        "violations": violations,
        "tight_cases": tight,
        "slack_cases": slack,
        "max_gap": max_gap,
        "zero_lower_cases": zero_lower,
        "zero_lower_slack_cases": zero_lower_slack,
        "terminal_drain": {
            "exact": "t-min(h,r)", "violations": drain_violations,
            "tight_cases": drain_tight
        },
        "examples": {"tight": tight_example, "slack": slack_example}
    })
}

fn encode_used(used: &[u8]) -> u32 {
    used.iter().fold(0u32, |acc, &x| acc * 3 + x as u32)
}

fn adaptive_rec(
    k: usize,
    t: usize,
    m: usize,
    h: usize,
    used: &mut [u8],
    pending: u32,
    memo: &mut HashMap<(usize, u32, u32), usize>,
) -> usize {
    if k == t {
        return 0;
    }
    let key = (k, encode_used(used), pending);
    if let Some(&value) = memo.get(&key) {
        return value;
    }
    let mut worst = 0usize;
    let mut legal = 0usize;
    for owner in 0..m {
        if pending & (1u32 << owner) != 0 || used[owner] >= 2 {
            continue;
        }
        legal += 1;
        used[owner] += 1;
        let after = pending | (1u32 << owner);
        let pending_owners: Vec<usize> = (0..m).filter(|&i| after & (1u32 << i) != 0).collect();
        let mut best = usize::MAX;
        for mask in 0..1u32 << pending_owners.len() {
            let mut next = after;
            let mut cost = 0usize;
            for (bit, &index) in pending_owners.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    next &= !(1u32 << index);
                    cost += 1;
                }
            }
            if next.count_ones() as usize > h {
                continue;
            }
            best = best.min(cost + adaptive_rec(k + 1, t, m, h, used, next, memo));
        }
        assert_ne!(best, usize::MAX, "no legal adaptive flush");
        worst = worst.max(best);
        used[owner] -= 1;
    }
    assert!(
        legal > 0,
        "enough zero-pending targets for adaptive arrivals"
    );
    memo.insert(key, worst);
    worst
}

fn adaptive_value(m: usize, h: usize, t: usize) -> usize {
    let mut used = vec![0u8; m];
    let mut memo = HashMap::new();
    adaptive_rec(0, t, m, h, &mut used, 0, &mut memo)
}

pub(super) fn adaptive() -> Value {
    let mut cases = 0u64;
    let mut violations = 0u64;
    let mut forced = 0u64;
    let mut free_hot = 0u64;
    let mut max_t = 0usize;
    let mut example = None;

    for m in 1usize..=5 {
        for h in 0usize..=m {
            let limit: usize = 2 * (m - h);
            for t in 1usize..=limit {
                assert!(m >= h + t.div_ceil(2), "target count condition");
                let value = adaptive_value(m, h, t);
                let expected = t.saturating_sub(h);
                cases += 1;
                max_t = max_t.max(t);
                if value < expected {
                    violations += 1;
                }
                if t > h {
                    forced += 1;
                } else {
                    free_hot += 1;
                }
                if example.is_none() && t > h {
                    example = Some(json!({
                        "m": m, "h": h, "t": t,
                        "forced_outputs": value, "expected": expected
                    }));
                }
            }
        }
    }

    assert_eq!(violations, 0, "adaptive forced publication violation");
    assert!(forced > 0 && free_hot > 0);

    json!({
        "owners_m": [1, 5],
        "condition": "m >= h + ceil(t/2)",
        "cases": cases,
        "max_t": max_t,
        "arrival_cap_per_owner": 2,
        "target_rule": "owner with zero pending",
        "violations": violations,
        "exact_value": "max(0,t-h)",
        "forced_first_output_cases": forced,
        "free_hot_cases": free_hot,
        "example": example
    })
}
