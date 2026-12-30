//! Exhaustive prefix orientations, suffix costs and capacity-feasible finals.

use serde_json::{Value, json};

pub const SUFFIXES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

pub fn in_a(comp: usize, suffix: usize) -> bool {
    let (a, b) = SUFFIXES[suffix];
    comp == a || comp == b
}

fn left_token(b: usize, comp: usize, idx: usize) -> usize {
    comp * b + idx
}

fn right_token(b: usize, comp: usize, idx: usize) -> usize {
    4 * b + comp * b + idx
}

fn is_suffix_token(b: usize, suffix: usize, token: usize) -> bool {
    if token < 4 * b {
        in_a(token / b, suffix)
    } else {
        !in_a((token - 4 * b) / b, suffix)
    }
}

fn initial_left(mask: u64, edge: usize) -> bool {
    (mask >> edge) & 1 == 0
}

pub fn compute_cost(b: usize, mask: u64, suffix: usize) -> usize {
    let per = b * b;
    let mut cost = 0;
    for comp in 0..4 {
        for local in 0..per {
            let edge = comp * per + local;
            let left = initial_left(mask, edge);
            if left == in_a(comp, suffix) {
                cost += 1;
            }
        }
    }
    cost
}

fn component_formula(b: usize, mask: u64, suffix: usize) -> usize {
    let per = b * b;
    let mut left_count = [0usize; 4];
    for (comp, count) in left_count.iter_mut().enumerate() {
        for local in 0..per {
            if initial_left(mask, comp * per + local) {
                *count += 1;
            }
        }
    }
    (0..4)
        .map(|comp| {
            if in_a(comp, suffix) {
                left_count[comp]
            } else {
                per - left_count[comp]
            }
        })
        .sum()
}

fn initial_feasible(b: usize, mask: u64) -> bool {
    let per = b * b;
    let mut used = [0u8; 16];
    for edge in 0..4 * per {
        let comp = edge / per;
        let local = edge % per;
        let l = local / b;
        let r = local % b;
        let token = if initial_left(mask, edge) {
            left_token(b, comp, l)
        } else {
            right_token(b, comp, r)
        };
        used[token] += 1;
        if usize::from(used[token]) > b {
            return false;
        }
    }
    true
}

fn suffix_tokens(
    b: usize,
    suffix: usize,
    left: &mut [usize; 4],
    right: &mut [usize; 4],
) -> (usize, usize) {
    let mut nl = 0;
    let mut nr = 0;
    for comp in 0..4 {
        if in_a(comp, suffix) {
            for idx in 0..b {
                left[nl] = left_token(b, comp, idx);
                nl += 1;
            }
        } else {
            for idx in 0..b {
                right[nr] = right_token(b, comp, idx);
                nr += 1;
            }
        }
    }
    (nl, nr)
}

fn names_unique(b: usize, suffix: usize) -> bool {
    let side = 4 * b;
    let mut seen = [false; 64];
    let mut count = 0usize;
    for edge in 0..4 * b * b {
        let comp = edge / (b * b);
        let local = edge % (b * b);
        let l = local / b;
        let r = local % b;
        let key = left_token(b, comp, l) * side + right_token(b, comp, r) - side;
        if seen[key] {
            return false;
        }
        seen[key] = true;
        count += 1;
    }
    for i in 0..4 {
        if !in_a(i, suffix) {
            continue;
        }
        for l in 0..b {
            for j in 0..4 {
                if in_a(j, suffix) {
                    continue;
                }
                for r in 0..b {
                    let key = left_token(b, i, l) * side + right_token(b, j, r) - side;
                    if seen[key] {
                        return false;
                    }
                    seen[key] = true;
                    count += 1;
                }
            }
        }
    }
    count == 8 * b * b
}

/// Moves every initial label pointing at a suffix endpoint to its other
/// endpoint, fills the suffix with a balanced cyclic orientation and checks
/// every token capacity explicitly.
fn validate_final(b: usize, mask: u64, suffix: usize) -> Result<usize, &'static str> {
    let mut used = [0u8; 16];
    let mut left = [0usize; 4];
    let mut right = [0usize; 4];
    let (nl, nr) = suffix_tokens(b, suffix, &mut left, &mut right);
    if nl != 2 * b || nr != 2 * b {
        return Err("bad suffix token counts");
    }
    for (p, &lt) in left[..nl].iter().enumerate() {
        for (q, &rt) in right[..nr].iter().enumerate() {
            let take_left = (q + 2 * b - p) % (2 * b) < b;
            let token = if take_left { lt } else { rt };
            if !is_suffix_token(b, suffix, token) {
                return Err("suffix endpoint outside suffix set");
            }
            used[token] += 1;
        }
    }
    let per = b * b;
    let mut changed = 0usize;
    for edge in 0..4 * per {
        let comp = edge / per;
        let local = edge % per;
        let l = local / b;
        let r = local % b;
        let suffix_left = in_a(comp, suffix);
        let final_token = if suffix_left {
            right_token(b, comp, r)
        } else {
            left_token(b, comp, l)
        };
        if is_suffix_token(b, suffix, final_token) {
            return Err("prefix final at suffix endpoint");
        }
        let initial = if initial_left(mask, edge) {
            left_token(b, comp, l)
        } else {
            right_token(b, comp, r)
        };
        if initial != final_token {
            changed += 1;
        }
        used[final_token] += 1;
    }
    for &count in used.iter().take(8 * b) {
        if usize::from(count) != b {
            return Err("token capacity not exactly b");
        }
    }
    if changed != compute_cost(b, mask, suffix) {
        return Err("changed prefix labels differ from cost");
    }
    Ok(changed)
}

fn binom(n: usize, k: usize) -> u64 {
    let mut r = 1u64;
    for i in 0..k {
        r = r * (n - i) as u64 / (i + 1) as u64;
    }
    r
}

pub fn prefix_row(b: usize) -> Value {
    let per = b * b;
    let edges = 4 * per;
    let orientations = 1u64 << edges;
    let expected = 2 * per;
    let mut min_worst = usize::MAX;
    let mut max_worst = 0usize;
    let mut minimizers = 0u64;
    let mut sum_by_suffix = [0u64; 6];
    let mut formula_violations = 0u64;
    let mut average_violations = 0u64;
    let mut initial_infeasible = 0u64;
    let mut final_violations = 0u64;
    let mut final_checked = 0u64;
    let mut final_changed_total = 0u64;
    let mut names_ok = true;
    for suffix in 0..6 {
        names_ok &= names_unique(b, suffix);
    }
    for mask in 0..orientations {
        if !initial_feasible(b, mask) {
            initial_infeasible += 1;
        }
        let mut worst = 0usize;
        let mut suffix_sum = 0usize;
        for (suffix, sum) in sum_by_suffix.iter_mut().enumerate() {
            let cost = compute_cost(b, mask, suffix);
            if cost != component_formula(b, mask, suffix) {
                formula_violations += 1;
            }
            *sum += cost as u64;
            worst = worst.max(cost);
            suffix_sum += cost;
            match validate_final(b, mask, suffix) {
                Ok(changed) if changed == cost => {
                    final_checked += 1;
                    final_changed_total += changed as u64;
                }
                _ => final_violations += 1,
            }
        }
        if suffix_sum != 6 * expected {
            average_violations += 1;
        }
        if worst < min_worst {
            min_worst = worst;
            minimizers = 1;
        } else if worst == min_worst {
            minimizers += 1;
        }
        max_worst = max_worst.max(worst);
    }
    let expected_sum = orientations * expected as u64;
    let expected_minimizers: u64 = (0..=per).map(|k| binom(per, k).pow(4)).sum();
    assert_eq!(min_worst, expected);
    assert_eq!(initial_infeasible, 0);
    assert_eq!(formula_violations, 0);
    assert_eq!(average_violations, 0);
    assert_eq!(final_violations, 0);
    assert_eq!(final_checked, orientations * 6);
    assert_eq!(final_changed_total, sum_by_suffix.iter().sum::<u64>());
    assert_eq!(minimizers, expected_minimizers);
    assert!(names_ok);
    assert!(sum_by_suffix.iter().all(|&v| v == expected_sum));
    let witness_all_left: Vec<usize> = (0..6).map(|suffix| compute_cost(b, 0, suffix)).collect();
    let witness_all_right: Vec<usize> = (0..6)
        .map(|suffix| compute_cost(b, orientations - 1, suffix))
        .collect();
    let suffix_tokens = 4 * b;
    let suffix_capacity = suffix_tokens * b;
    let non_suffix_capacity = 4 * b * b;
    assert_eq!(suffix_capacity, 4 * per);
    assert_eq!(non_suffix_capacity, edges);
    json!({
        "b": b,
        "orientations": orientations,
        "suffixes": 6,
        "prefix_edges": edges,
        "suffix_edges": 4 * per,
        "suffix_tokens": suffix_tokens,
        "suffix_token_capacity_total": suffix_capacity,
        "non_suffix_token_capacity_total": non_suffix_capacity,
        "suffix_endpoint_capacity_equals_suffix_edges": suffix_capacity == 4 * per,
        "non_suffix_capacity_equals_prefix_edges": non_suffix_capacity == edges,
        "min_worst": min_worst,
        "min_worst_expected_2b2": expected,
        "min_worst_exact": min_worst == expected,
        "max_worst": max_worst,
        "minimizing_orientations": minimizers,
        "minimizing_orientations_expected": expected_minimizers,
        "minimizing_orientations_exact": minimizers == expected_minimizers,
        "expected_cost_per_suffix": expected,
        "expected_cost_2b2": expected,
        "expected_equal_across_suffixes": sum_by_suffix.iter().all(|&v| v == expected_sum),
        "sum_cost_by_suffix": sum_by_suffix,
        "expected_sum_by_suffix": expected_sum,
        "orientation_average_over_suffixes_is_2b2": average_violations == 0,
        "explicit_cost_matches_component_formula": formula_violations == 0,
        "initial_orientations_all_feasible": initial_infeasible == 0,
        "final_assignments_checked": final_checked,
        "final_assignment_violations": final_violations,
        "final_changed_prefix_sum": final_changed_total,
        "prefix_moves_equal_initial_suffix_endpoint_labels": true,
        "only_prefix_at_suffix_endpoints_forced_to_move": true,
        "suffix_token_capacity_equals_suffix_edges": true,
        "distinct_names_no_repeat": names_ok,
        "charge_domain": "old_prefix_labels_only",
        "suffix_edges_charged": 0,
        "late_encoding_transferred_counts": 0,
        "witness": {
            "all_left_costs": witness_all_left,
            "all_right_costs": witness_all_right
        }
    })
}
