//! Exact finite enumeration and structural checks for the pilot bound.

use crate::model::{self, Kind};

pub fn factorial(n: usize) -> u128 {
    (2..=n).fold(1_u128, |acc, k| acc * k as u128)
}

fn choose(n: usize, k: usize) -> u128 {
    if k > n {
        return 0;
    }
    factorial(n) / (factorial(k) * factorial(n - k))
}

/// Number of length-`n` words over `pages` symbols with every symbol count <= b.
pub fn exact_ways(pages: usize, n: usize, b: usize) -> u128 {
    let mut dp = vec![0_u128; n + 1];
    dp[0] = 1;
    for _ in 0..pages {
        let mut next = vec![0_u128; n + 1];
        for total in 0..=n {
            let mut acc = 0_u128;
            for k in 0..=b.min(total) {
                acc += choose(total, k) * dp[total - k];
            }
            next[total] = acc;
        }
        dp = next;
    }
    dp[n]
}

fn enumerate_occupancy(
    index: usize,
    remaining: usize,
    pages: usize,
    b: usize,
    counts: &mut [usize],
    visit: &mut impl FnMut(&[usize]),
) {
    if index + 1 == pages {
        if remaining <= b {
            counts[index] = remaining;
            visit(counts);
        }
        return;
    }
    for k in 0..=b.min(remaining) {
        counts[index] = k;
        enumerate_occupancy(index + 1, remaining - k, pages, b, counts, visit);
    }
}

/// Directly sum multinomial coefficients over every bounded occupancy vector.
pub fn enumerated_ways(pages: usize, n: usize, b: usize) -> u128 {
    let nf = factorial(n);
    let mut total = 0_u128;
    let mut counts = vec![0_usize; pages];
    enumerate_occupancy(0, n, pages, b, &mut counts, &mut |ks| {
        let mut denominator = 1_u128;
        for &k in ks {
            denominator *= factorial(k);
        }
        total += nf / denominator;
    });
    total
}

pub fn log_exact_probability(pages: usize, n: usize, b: usize) -> Option<f64> {
    let ways = exact_ways(pages, n, b);
    if ways == 0 {
        return None;
    }
    let total = (pages as f64).powi(n as i32);
    Some((ways as f64).ln() - total.ln())
}

fn for_compositions(
    total: usize,
    index: usize,
    parts: usize,
    current: &mut [usize],
    visit: &mut impl FnMut(&[usize]),
) {
    if index + 1 == parts {
        current[index] = total;
        visit(current);
        return;
    }
    for k in 0..=total {
        current[index] = k;
        for_compositions(total - k, index + 1, parts, current, visit);
    }
}

fn weighted_sequence_count(sizes: &[usize], n: usize, b: usize) -> u128 {
    let pages = sizes.len();
    let nf = factorial(n);
    let mut total = 0_u128;
    let mut counts = vec![0_usize; pages];
    enumerate_occupancy(0, n, pages, b, &mut counts, &mut |ks| {
        let mut multinomial = nf;
        let mut weight = 1_u128;
        for (index, &k) in ks.iter().enumerate() {
            multinomial /= factorial(k);
            weight *= (sizes[index] as u128).pow(k as u32);
        }
        total += multinomial * weight;
    });
    total
}

pub fn balanced_composition_max(
    universe: usize,
    pages: usize,
    n: usize,
    b: usize,
) -> (bool, u128, u128, bool) {
    let mut sizes_list = Vec::new();
    for_compositions(
        universe,
        0,
        pages,
        &mut vec![0_usize; pages],
        &mut |sizes| sizes_list.push(sizes.to_vec()),
    );
    let balanced_value = sizes_list
        .iter()
        .find(|sizes| {
            let low = *sizes.iter().min().unwrap();
            let high = *sizes.iter().max().unwrap();
            high - low <= 1
        })
        .map_or(0, |sizes| weighted_sequence_count(sizes, n, b));
    let values: Vec<u128> = sizes_list
        .iter()
        .map(|sizes| weighted_sequence_count(sizes, n, b))
        .collect();
    let maximum = values.iter().copied().max().unwrap_or(0);
    let mut all_balanced_equal = true;
    let mut unbalanced_strict = true;
    for (sizes, &value) in sizes_list.iter().zip(&values) {
        let low = *sizes.iter().min().unwrap();
        let high = *sizes.iter().max().unwrap();
        if high - low <= 1 {
            all_balanced_equal &= value == balanced_value;
        } else if value >= maximum {
            unbalanced_strict = false;
        }
    }
    (
        all_balanced_equal,
        balanced_value,
        maximum,
        unbalanced_strict,
    )
}

pub fn binomial_central_check(b: usize, n: usize, total: usize) -> (bool, bool) {
    let low = n.saturating_sub(b);
    let high = b.min(n);
    if low > high {
        return (true, false);
    }
    if low == 0 && high >= n {
        return (true, false);
    }
    let value = |left: usize| {
        let right = total - left;
        let mut acc = 0_u128;
        for k in low..=high {
            acc +=
                choose(n, k) * (left as u128).pow(k as u32) * (right as u128).pow((n - k) as u32);
        }
        acc
    };
    let center_floor = total / 2;
    let center_ceil = total.div_ceil(2);
    let best_balanced = value(center_floor).max(value(center_ceil));
    let mut max = 0_u128;
    for left in 0..=total {
        max = max.max(value(left));
    }
    (best_balanced == max, total.is_multiple_of(2))
}

#[derive(Clone, Debug, Default)]
pub struct FiniteSummary {
    pub grid_cases: u64,
    pub exact_corner_cases: u64,
    pub enumerated_matches: u64,
    pub infeasible_above_capacity: u64,
    pub infeasible_preceding_pages: u64,
    pub smoothing_universe_cases: u64,
    pub smoothing_balanced_unique: u64,
    pub smoothing_balanced_ties: u64,
    pub smoothing_unbalanced_strict: u64,
    pub binomial_central_cases: u64,
    pub binomial_unique: u64,
    pub binomial_ties: u64,
}

pub fn run_finite_checks() -> FiniteSummary {
    let mut summary = FiniteSummary::default();
    for pages in 1_usize..=4 {
        for b in 1_usize..=6 {
            for n in 1..=pages * b {
                let upper = model::upper_log_probability(n as u64, pages as u64, b as u32);
                let exact = log_exact_probability(pages, n, b).expect("valid case");
                let log = upper.scaled_upper as f64 / model::SCALE as f64;
                assert!(
                    log >= exact,
                    "upper bound below exact: pages={pages} b={b} n={n}"
                );
                assert!(
                    log - exact < 20.0,
                    "loose upper bound: pages={pages} b={b} n={n}"
                );
                summary.grid_cases += 1;
                if n == pages * b {
                    assert!(upper.exact_corner);
                    assert_eq!(upper.slack, 0);
                    let expected = factorial(n) / factorial(b).pow(pages as u32);
                    assert_eq!(exact_ways(pages, n, b), expected);
                    summary.exact_corner_cases += 1;
                }
            }
            assert_eq!(exact_ways(pages, pages * b + 1, b), 0);
            summary.infeasible_above_capacity += 1;
            assert_eq!(exact_ways(pages - 1, pages * b, b), 0);
            summary.infeasible_preceding_pages += 1;
        }
    }
    for pages in 1_usize..=4 {
        for b in 1_usize..=4 {
            for n in 0..=10.min(pages * b) {
                let enumerated = enumerated_ways(pages, n, b);
                assert_eq!(enumerated, exact_ways(pages, n, b));
                summary.enumerated_matches += 1;
            }
        }
    }
    for (universe, pages, n, b) in [
        (8_usize, 3_usize, 4_usize, 2_usize),
        (9, 3, 5, 2),
        (10, 4, 5, 2),
        (10, 4, 6, 2),
        (12, 4, 6, 3),
        (12, 4, 8, 3),
        (7, 3, 4, 3),
        (11, 3, 6, 3),
        (12, 3, 8, 4),
        (14, 3, 10, 6),
    ] {
        let (all_equal, balanced, max, strict) = balanced_composition_max(universe, pages, n, b);
        assert!(all_equal, "balanced compositions must tie");
        assert_eq!(balanced, max, "balanced composition must be maximal");
        assert!(
            strict,
            "unbalanced composition must be strictly smaller: universe={universe} pages={pages} n={n} b={b} balanced={balanced} max={max}"
        );
        summary.smoothing_universe_cases += 1;
        if universe.is_multiple_of(pages) {
            summary.smoothing_balanced_unique += 1;
        } else {
            summary.smoothing_balanced_ties += 1;
        }
        summary.smoothing_unbalanced_strict += 1;
    }
    for b in 1_usize..=6 {
        for n in b + 1..=2 * b {
            for total in 2_usize..=12 {
                let (max_ok, unique) = binomial_central_check(b, n, total);
                assert!(max_ok, "central interval must maximize at half");
                summary.binomial_central_cases += 1;
                if unique {
                    summary.binomial_unique += 1;
                } else {
                    summary.binomial_ties += 1;
                }
            }
        }
    }
    summary
}

pub fn table_checks() -> (u64, bool) {
    let mut cases = 0_u64;
    let mut all_collision_conditions = true;
    for pb in model::PB {
        let p = model::identifier_count(Kind::P, pb);
        let r = model::identifier_count(Kind::R, pb);
        for occupancy in model::OCCUPANCY_PERCENT {
            let mp = model::page_count(p, Kind::P.capacity(), occupancy);
            let mr = model::page_count(r, Kind::R.capacity(), occupancy);
            model::check_minimal_pages(p, Kind::P.capacity(), occupancy, mp);
            model::check_minimal_pages(r, Kind::R.capacity(), occupancy, mr);
            all_collision_conditions &= model::collision_union_below_half(p, r);
            cases += 1;
        }
    }
    (cases, all_collision_conditions)
}
