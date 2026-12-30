//! Compare spacing alone with the stronger fixed-first-leaf invariant.

use super::grid::GridReport;
use serde_json::{Value, json};

pub fn min_n_for_leaves(b: usize, d: usize, leaves: usize) -> usize {
    if leaves == 0 {
        return 0;
    }
    let partials = leaves.div_ceil(d + 1);
    b * leaves - (b - 1) * partials
}

pub fn formula_max_leaves(b: usize, d: usize, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let mut leaves = 1usize;
    while min_n_for_leaves(b, d, leaves + 1) <= n {
        leaves += 1;
    }
    leaves
}

pub fn report(grids: &[GridReport]) -> Value {
    let mut rows = Vec::new();
    let mut total_slack_cells = 0u64;
    let mut max_slack = 0usize;
    let mut tight_cells = 0u64;
    for grid in grids {
        let b = grid.b;
        let d = grid.d;
        let cap = grid.cap;
        let actual: Vec<usize> = grid.levels.iter().map(|level| level.max_leaves).collect();
        assert_eq!(actual.len(), cap + 1);
        let bound: Vec<usize> = (0..=cap).map(|n| formula_max_leaves(b, d, n)).collect();
        for (n, &reached) in actual.iter().enumerate() {
            let exact = crate::spacing::most(n as u128, b as u128, d as u128);
            assert_eq!(reached as u128, exact);
        }
        let slack: Vec<usize> = actual
            .iter()
            .zip(&bound)
            .map(|(&a, &c)| {
                assert!(a <= c, "actual max leaves exceeds formula bound");
                c - a
            })
            .collect();
        let mut slack_ns = Vec::new();
        for n in 0..=cap {
            if slack[n] == 0 {
                tight_cells += 1;
            } else {
                total_slack_cells += 1;
                max_slack = max_slack.max(slack[n]);
                slack_ns.push(json!({
                    "n": n, "actual": actual[n], "formula": bound[n],
                    "slack": slack[n]
                }));
            }
        }
        let mut leaf_slack = Vec::new();
        let max_reached_leaves = actual.iter().copied().max().unwrap_or(0);
        let formula_max = bound[cap];
        for leaves in 1..=max_reached_leaves.max(formula_max) {
            let formula_min_n = min_n_for_leaves(b, d, leaves);
            let actual_min_n = grid.earliest.get(&leaves).copied();
            if let Some(actual_n) = actual_min_n {
                if actual_n > formula_min_n {
                    leaf_slack.push(json!({
                        "leaves": leaves, "formula_min_n": formula_min_n,
                        "actual_min_n": actual_n, "slack_n": actual_n - formula_min_n
                    }));
                }
            } else if formula_min_n <= cap {
                leaf_slack.push(json!({
                    "leaves": leaves, "formula_min_n": formula_min_n,
                    "actual_min_n": null, "reached_by_cap": false
                }));
            }
        }
        rows.push(json!({
            "b": b, "d": d, "cap": cap,
            "actual_max_leaves": actual,
            "formula_max_leaves": bound,
            "slack": slack,
            "tight_cells": (0..=cap).filter(|&n| slack[n] == 0).count(),
            "slack_cells": slack_ns.len(),
            "slack_ns": slack_ns,
            "formula_min_n_by_leaves": leaf_slack,
            "formula_is_tight_everywhere": slack.iter().all(|&s| s == 0),
            "cap_max_reached_leaves": max_reached_leaves,
            "earliest_n_by_leaves": grid.earliest.iter().map(|(&leaves, &n)| json!({"leaves": leaves, "n": n})).collect::<Vec<_>>()
        }));
    }
    for grid in grids {
        for &leaves in grid.earliest.keys() {
            let formula_min_n = min_n_for_leaves(grid.b, grid.d, leaves);
            assert!(grid.earliest[&leaves] >= formula_min_n);
        }
    }
    json!({
        "formula": "max L>=1 with b*L-(b-1)*ceil(L/(d+1)) <= n; L=0 at n=0",
        "fixed_first_exact_matches":tight_cells+total_slack_cells,
        "rows": rows,
        "total_cells": tight_cells + total_slack_cells,
        "tight_cells": tight_cells,
        "slack_cells": total_slack_cells,
        "max_slack_leaves": max_slack,
        "formula_tight_everywhere": total_slack_cells == 0
    })
}
