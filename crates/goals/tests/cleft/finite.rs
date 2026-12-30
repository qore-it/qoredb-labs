//! Exact small exhaustion for cluster capacities, unknown routes,
//! unbalanced histories, monotonicity, window size and empty gaps.

use serde_json::{Value, json};

fn ipow(mut base: u128, mut exp: usize) -> u128 {
    let mut out = 1_u128;
    while exp > 0 {
        if exp & 1 == 1 {
            out = out.checked_mul(base).expect("small power");
        }
        exp >>= 1;
        if exp > 0 {
            base = base.checked_mul(base).expect("small power");
        }
    }
    out
}

fn balanced_product(budget: u128, parts: usize) -> u128 {
    assert!(parts > 0);
    let low = budget / parts as u128;
    let rem = (budget % parts as u128) as usize;
    ipow(low, parts - rem) * ipow(low + 1, rem)
}

fn capped_max(budget: u128, caps: &[u128]) -> u128 {
    fn rec(index: usize, left: u128, caps: &[u128], product: u128, best: &mut u128) {
        if index == caps.len() {
            *best = (*best).max(product);
            return;
        }
        let limit = caps[index].min(left);
        for k in 1..=limit {
            rec(index + 1, left - k, caps, product * k, best);
        }
    }
    let mut best = 0;
    rec(0, budget, caps, 1, &mut best);
    best
}

fn compositions(total: u128, parts: usize, out: &mut Vec<Vec<u128>>) {
    fn rec(left: u128, parts: usize, prefix: &mut Vec<u128>, out: &mut Vec<Vec<u128>>) {
        if parts == 1 {
            if left >= 1 {
                prefix.push(left);
                out.push(prefix.clone());
                prefix.pop();
            }
            return;
        }
        for first in 1..=left.saturating_sub(parts as u128 - 1) {
            prefix.push(first);
            rec(left - first, parts - 1, prefix, out);
            prefix.pop();
        }
    }
    let mut prefix = Vec::new();
    rec(total, parts, &mut prefix, out);
}

fn ceil_log2(n: u128) -> u32 {
    if n <= 1 {
        0
    } else {
        u128::BITS - (n - 1).leading_zeros()
    }
}

fn capacity_checks() -> Value {
    let mut ordered = 0_u64;
    let mut unbalanced = 0_u64;
    let mut strict_smaller = 0_u64;
    let mut equalized_cases = 0_u64;
    for total in 2_u128..=9 {
        for parts in 2_usize..=3 {
            if parts as u128 > total {
                continue;
            }
            let mut tuples = Vec::new();
            compositions(total, parts, &mut tuples);
            let best = balanced_product(total, parts);
            let mut max_product = 0;
            let mut balanced_count = 0;
            for caps in &tuples {
                let product: u128 = caps.iter().product();
                max_product = max_product.max(product);
                let low = *caps.iter().min().unwrap();
                let high = *caps.iter().max().unwrap();
                if high - low <= 1 {
                    assert_eq!(product, best, "equalized capacities tie");
                    balanced_count += 1;
                } else {
                    unbalanced += 1;
                    assert!(product < best, "unbalanced capacities must lose");
                    strict_smaller += 1;
                }
                ordered += 1;
            }
            assert_eq!(max_product, best);
            assert!(balanced_count > 0);
            equalized_cases += 1;
        }
    }
    let mut route_unbalanced = 0_u64;
    let mut route_slack_cases = 0_u64;
    let mut route_cap_equal = 0_u64;
    for total in 2_u128..=9 {
        for parts in 2_usize..=3 {
            if parts as u128 > total {
                continue;
            }
            let mut tuples = Vec::new();
            compositions(total, parts, &mut tuples);
            for caps in &tuples {
                for budget in 1_u128..=10 {
                    let max = capped_max(budget, caps);
                    let unconstrained = balanced_product(budget, parts);
                    assert!(max <= unconstrained, "cap-free product upper-bounds route");
                    let low = *caps.iter().min().unwrap();
                    let high = *caps.iter().max().unwrap();
                    if high - low > 1 && max < unconstrained {
                        route_unbalanced += 1;
                    }
                    if max < unconstrained {
                        route_slack_cases += 1;
                    }
                    if low >= (budget as usize).div_ceil(parts) as u128 {
                        assert_eq!(max, unconstrained, "nonbinding caps attain equalized max");
                        route_cap_equal += 1;
                    }
                }
            }
        }
    }
    json!({
        "capacity_ordered_tuples": ordered,
        "unbalanced_capacity_tuples": unbalanced,
        "unbalanced_strict_smaller": strict_smaller,
        "equalized_capacity_grids": equalized_cases,
        "route_unbalanced_slack_cases": route_unbalanced,
        "route_cap_interaction_cases": route_slack_cases,
        "route_nonbinding_equal_cases": route_cap_equal
    })
}

struct SmallCase {
    b: usize,
    r: usize,
    caps: Vec<u128>,
    leftover: usize,
}

fn enumerate_route_subsets(case: &SmallCase) -> (u128, u128, u128, u128) {
    let w = case.r * case.b + 1;
    let g = case.caps.len();
    let n = g * w + case.leftover;
    let budget = n - 1;
    let total_blocks: usize = case.caps.iter().sum::<u128>() as usize;
    assert!(total_blocks <= 12, "small subset mask");
    let inputs: u128 = case.caps.iter().product();
    let mut max_covered = 0_u128;
    for mask in 0_u32..(1_u32 << total_blocks) {
        if mask.count_ones() as usize > budget {
            continue;
        }
        let mut covered = 1_u128;
        let mut offset = 0_usize;
        for cap in &case.caps {
            let width = *cap as usize;
            let marked = ((mask >> offset) & ((1_u32 << width) - 1)).count_ones() as u128;
            covered *= marked;
            offset += width;
        }
        max_covered = max_covered.max(covered);
    }
    let capped = capped_max(budget as u128, &case.caps);
    assert_eq!(max_covered, capped, "subset and capped allocation agree");
    let balanced = balanced_product(budget as u128, g);
    let distinct = inputs.div_ceil(max_covered.max(1));
    (max_covered, balanced, ceil_log2(distinct) as u128, inputs)
}

fn route_checks() -> Value {
    let cases = [
        SmallCase {
            b: 1,
            r: 1,
            caps: vec![3],
            leftover: 0,
        },
        SmallCase {
            b: 1,
            r: 1,
            caps: vec![2, 2],
            leftover: 0,
        },
        SmallCase {
            b: 1,
            r: 1,
            caps: vec![2, 3],
            leftover: 0,
        },
        SmallCase {
            b: 1,
            r: 2,
            caps: vec![4, 4],
            leftover: 0,
        },
        SmallCase {
            b: 1,
            r: 1,
            caps: vec![3, 3],
            leftover: 1,
        },
        SmallCase {
            b: 2,
            r: 1,
            caps: vec![1, 3],
            leftover: 0,
        },
        SmallCase {
            b: 1,
            r: 1,
            caps: vec![2, 2, 2],
            leftover: 1,
        },
    ];
    let mut rows = Vec::new();
    let mut checks = 0_u64;
    for case in &cases {
        let (max, balanced, bits, inputs) = enumerate_route_subsets(case);
        assert!(max <= balanced);
        assert!(max > 0);
        let unbalanced = case.caps.iter().max().unwrap() - case.caps.iter().min().unwrap() > 1;
        if unbalanced {
            assert!(max <= balanced);
        }
        checks += 1;
        rows.push(json!({
            "b": case.b, "r": case.r, "w": case.r * case.b + 1,
            "caps": case.caps.iter().map(|v| *v as u64).collect::<Vec<_>>(),
            "leftover": case.leftover,
            "n": case.caps.len() * (case.r * case.b + 1) + case.leftover,
            "inputs": inputs.to_string(),
            "max_covered": max.to_string(),
            "balanced_covered_upper": balanced.to_string(),
            "slack": (balanced - max).to_string(),
            "unbalanced_history": unbalanced,
            "required_lower_bits": bits
        }));
    }
    json!({"cases": rows, "checked": checks})
}

fn block_covered(f: &[u8], block: usize, gap: bool) -> bool {
    let first = if gap { 3 * block } else { 2 * block };
    f[first] == 0 && f[first + 1] == 1
}

fn monotonicity_route(c: usize, gap: bool) -> (u64, u64, u64) {
    let coords = if gap { 3 * c - 1 } else { 2 * c };
    let mut monotone_functions = 0_u64;
    let mut max_monotone = 0_u64;
    let mut max_any = 0_u64;
    for mask in 0_u32..(1_u32 << coords) {
        let f: Vec<u8> = (0..coords).map(|i| ((mask >> i) & 1) as u8).collect();
        let monotone = f.windows(2).all(|pair| pair[0] <= pair[1]);
        let covered = (0..c)
            .filter(|&block| block_covered(&f, block, gap))
            .count() as u64;
        if monotone {
            monotone_functions += 1;
            max_monotone = max_monotone.max(covered);
        }
        max_any = max_any.max(covered);
    }
    assert!(monotone_functions > 0);
    assert_eq!(max_monotone, 1, "one monotone increase covers one block");
    assert_eq!(max_any, c as u64, "nonmonotone route covers every block");
    (monotone_functions, max_monotone, max_any)
}

fn counterexample_checks() -> Value {
    let (mono_plain, max_mono_plain, max_any_plain) = monotonicity_route(3, false);
    let (mono_gap, max_mono_gap, max_any_gap) = monotonicity_route(3, true);
    assert_eq!(max_mono_plain, 1);
    assert_eq!(max_mono_gap, 1);
    assert_eq!(max_any_plain, 3);
    assert_eq!(max_any_gap, 3);
    // Allow window of r+1 pages: a constant route p=0 covers both
    // capacity-one leaves of every two-name block.
    let constant = |r: usize| {
        (0..2)
            .map(|start: usize| {
                (0..3)
                    .filter(|&block| {
                        let names = [2 * block, 2 * block + 1];
                        names
                            .iter()
                            .enumerate()
                            .all(|(page, _)| (start..start + r).contains(&page))
                    })
                    .count()
            })
            .max()
            .unwrap()
    };
    let (window_one_covers_all, window_two_covers_all) = (constant(1), constant(2));
    assert_eq!((window_one_covers_all, window_two_covers_all), (0, 3));
    json!({
        "monotonicity": {
            "blocks": 3, "b": 1, "r": 1, "w": 2,
            "functions": 1_u64 << 6,
            "monotone_functions": mono_plain,
            "max_covered_monotone": max_mono_plain,
            "max_covered_nonmonotone": max_any_plain,
            "empty_gap_functions": 1_u64 << 8,
            "empty_gap_monotone_functions": mono_gap,
            "max_covered_monotone_with_gap": max_mono_gap,
            "max_covered_nonmonotone_with_gap": max_any_gap,
            "note": "nonmonotone maps can oscillate between two page indices, so they break the n-1 change budget; no theorem is claimed for them"
        },
        "window": {
            "blocks": 3, "b": 1, "r": 1,
            "window_one_constant_max_covered": window_one_covers_all,
            "window_two_constant_max_covered": window_two_covers_all,
            "note": "r+1 pages hold rb+1 names; the r-page cap is what forces a change inside each w=rb+1 block, not consecutiveness alone"
        },
        "orientations": {
            "cluster_capacity_orders_enumerated": true,
            "symmetric_product": true,
            "page_jump_size": "arbitrary positive integer jump still consumes one of at most m-1<=n-1 strict increases",
            "empty_address_gaps": "inserted gap coordinates in the exhaustive route test do not change max_monotone or max_nonmonotone"
        }
    })
}

pub fn verify() -> Value {
    let capacity = capacity_checks();
    let route = route_checks();
    let small = counterexample_checks();
    json!({
        "capacity": capacity,
        "unknown_advice": route,
        "small_controls": small,
        "note": "capacity tuples are ordered and include unbalanced histories; unknown routes are exhaustively enumerated as subsets of marked w-blocks under n-1 breakpoints"
    })
}
