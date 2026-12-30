//! Enumerate balanced suffix assignments and the complete b=1 final graph.

use super::model::in_a;
use serde_json::{Value, json};

fn suffix_assignment_row(b: usize) -> Value {
    let side = 2 * b;
    let bits = side * side;
    let total = 1u64 << bits;
    let mut feasible = 0u64;
    for mask in 0..total {
        let mut left = [0u8; 4];
        let mut right = [0u8; 4];
        let mut ok = true;
        for (p, lp) in left.iter_mut().enumerate().take(side) {
            for (q, rq) in right.iter_mut().enumerate().take(side) {
                if (mask >> (p * side + q)) & 1 == 0 {
                    *lp += 1;
                    if usize::from(*lp) > b {
                        ok = false;
                    }
                } else {
                    *rq += 1;
                    if usize::from(*rq) > b {
                        ok = false;
                    }
                }
            }
        }
        if ok {
            feasible += 1;
        }
    }
    let expected = if b == 1 { 2 } else { 90 };
    assert_eq!(feasible, expected);
    json!({
        "b": b,
        "suffix_side_tokens": side,
        "suffix_edges": bits,
        "enumerated_orientations": total,
        "feasible_balanced_assignments": feasible,
        "expected": expected
    })
}

fn full_b1() -> Value {
    let mut per_suffix = Vec::new();
    let mut total_feasible = 0u64;
    let mut prefix_violations = 0u64;
    let mut fullness_violations = 0u64;
    for suffix in 0..6 {
        let mut edges = Vec::new();
        for comp in 0..4 {
            let left = comp;
            let right = 4 + comp;
            edges.push((left, right));
        }
        for i in 0..4 {
            if !in_a(i, suffix) {
                continue;
            }
            for j in 0..4 {
                if in_a(j, suffix) {
                    continue;
                }
                edges.push((i, 4 + j));
            }
        }
        assert_eq!(edges.len(), 8);
        let mut feasible = 0u64;
        for mask in 0..256usize {
            let mut used = [0u8; 8];
            let mut ok = true;
            for (e, &(left, right)) in edges.iter().enumerate() {
                let token = if (mask >> e) & 1 == 0 { left } else { right };
                used[token] += 1;
                if used[token] > 1 {
                    ok = false;
                    break;
                }
            }
            if !ok {
                continue;
            }
            feasible += 1;
            if used.iter().any(|&v| v != 1) {
                fullness_violations += 1;
            }
            for comp in 0..4 {
                let want_right = in_a(comp, suffix);
                let got_right = (mask >> comp) & 1 == 1;
                if want_right != got_right {
                    prefix_violations += 1;
                }
            }
        }
        total_feasible += feasible;
        per_suffix.push(feasible);
    }
    assert_eq!(per_suffix, vec![2; 6]);
    assert_eq!(prefix_violations, 0);
    assert_eq!(fullness_violations, 0);
    json!({
        "feasible_full_assignments_by_suffix": per_suffix,
        "total_feasible_full_assignments": total_feasible,
        "prefix_endpoint_violations": prefix_violations,
        "fullness_violations": fullness_violations,
        "suffixes_checked": 6,
        "enumerated_assignments_per_suffix": 256
    })
}

pub fn report() -> Value {
    json!({
        "balanced_suffix_assignments": [suffix_assignment_row(1), suffix_assignment_row(2)],
        "full_graph_b1": full_b1()
    })
}
