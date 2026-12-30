//! Independent allocation DP across prefix groups and finite suffix domains.

use serde_json::{Value, json};

const B_VALUES: [usize; 4] = [2, 3, 4, 5];
const D_VALUES: [usize; 3] = [1, 2, 3];
const CAP: usize = 24;
const NONE: usize = usize::MAX;

fn least(leaves: usize, b: usize, d: usize) -> usize {
    if leaves < 2 {
        return leaves;
    }
    b * leaves - (b - 1) * (leaves - 1).div_ceil(d + 1)
}

fn most(n: usize, b: usize, d: usize) -> usize {
    let mut leaves = 0;
    while least(leaves + 1, b, d) <= n {
        leaves += 1;
    }
    assert!(least(leaves, b, d) <= n && least(leaves + 1, b, d) > n);
    leaves
}

// dp[p][n]: maximum leaves over exactly p nonempty groups and n names.
fn exact_table(b: usize, d: usize, cap: usize, domain: Option<usize>) -> Vec<Vec<usize>> {
    let mut table = vec![vec![NONE; cap + 1]; cap + 1];
    table[0][0] = 0;
    for p in 1..=cap {
        for n in p..=cap {
            let max_group = domain.map_or(n, |size| n.min(size));
            let upper = max_group.min(n - (p - 1));
            let mut best = NONE;
            for k in 1..=upper {
                let prev = table[p - 1][n - k];
                if prev == NONE {
                    continue;
                }
                let value = prev + most(k, b, d);
                if best == NONE || value > best {
                    best = value;
                }
            }
            table[p][n] = best;
        }
    }
    table
}

// dp[g][n]: maximum leaves over at most g groups, allowing empty choices.
fn empty_table(b: usize, d: usize, cap: usize) -> Vec<Vec<usize>> {
    let mut table = vec![vec![NONE; cap + 1]; cap + 1];
    table[0][0] = 0;
    for groups in 1..=cap {
        for n in 0..=cap {
            let mut best = NONE;
            for k in 0..=n {
                let prev = table[groups - 1][n - k];
                if prev == NONE {
                    continue;
                }
                let value = prev + most(k, b, d);
                if best == NONE || value > best {
                    best = value;
                }
            }
            table[groups][n] = best;
        }
    }
    table
}

fn max_opt(a: usize, b: usize) -> usize {
    if a == NONE {
        b
    } else if b == NONE {
        a
    } else {
        a.max(b)
    }
}

fn domain_report(b: usize, d: usize, unbounded: &[Vec<usize>], examples: &mut Vec<Value>) -> Value {
    let mut feasible = 0u64;
    let mut equal = 0u64;
    let mut strict = 0u64;
    let mut equal_below_concentration = 0u64;
    let mut infeasible = 0u64;
    let mut cells = 0u64;
    let mut row_example = Value::Null;
    for suffix_cap in 0..=CAP {
        let bounded = exact_table(b, d, CAP, Some(suffix_cap));
        for n in 0..=CAP {
            for p in 0..=CAP {
                let value = bounded[p][n];
                let base = unbounded[p][n];
                if p == 0 {
                    assert_eq!(value, base);
                    continue;
                }
                cells += 1;
                let is_feasible = n >= p && n <= p * suffix_cap;
                if !is_feasible {
                    assert_eq!(value, NONE, "infeasible bounded domain");
                    infeasible += 1;
                    continue;
                }
                assert_ne!(value, NONE);
                assert!(value <= base, "domain cannot exceed unbounded max");
                feasible += 1;
                if value == base {
                    equal += 1;
                } else {
                    strict += 1;
                    if row_example.is_null() {
                        let example = json!({
                            "b": b,
                            "d": d,
                            "n": n,
                            "p": p,
                            "suffix_cap": suffix_cap,
                            "unbounded_max": base,
                            "bounded_max": value,
                            "gap": base - value
                        });
                        if examples.len() < 8 {
                            examples.push(example.clone());
                        }
                        row_example = example;
                    }
                }
                if suffix_cap > n - p {
                    assert_eq!(value, base, "nonbinding suffix domain");
                } else if value == base {
                    equal_below_concentration += 1;
                }
            }
        }
    }
    assert!(strict > 0, "some suffix domain constrains concentration");
    assert!(
        equal_below_concentration > 0,
        "spread can match concentration below domain threshold"
    );
    json!({
        "suffix_sizes_tested": CAP + 1,
        "cells": cells,
        "feasible": feasible,
        "equal_unbounded": equal,
        "strictly_reduced": strict,
        "infeasible": infeasible,
        "equal_below_concentration_threshold": equal_below_concentration,
        "criterion": "suffix cap >= n-p+1 always attains the unbounded maximum",
        "example_reduced": row_example
    })
}

pub fn report() -> Value {
    let mut rows = Vec::new();
    let mut examples = Vec::new();
    let mut totals_exact = 0u64;
    let mut totals_empty = 0u64;
    let mut totals_infeasible = 0u64;
    for b in B_VALUES {
        for d in D_VALUES {
            let table = exact_table(b, d, CAP, None);
            let empty = empty_table(b, d, CAP);
            let mut exact_cells = 0u64;
            let mut empty_cells = 0u64;
            let mut infeasible_cells = 0u64;
            for n in 0..=CAP {
                for p in 0..=CAP {
                    let value = table[p][n];
                    if p == 0 {
                        assert_eq!(value, if n == 0 { 0 } else { NONE });
                    } else if p <= n {
                        let expected = p - 1 + most(n - p + 1, b, d);
                        assert_eq!(value, expected, "fixed-p maximum formula");
                        exact_cells += 1;
                    } else {
                        assert_eq!(value, NONE, "too many nonempty groups");
                        infeasible_cells += 1;
                    }

                    let mut support_best = NONE;
                    for row in &table[..=p] {
                        support_best = max_opt(support_best, row[n]);
                    }
                    assert_eq!(empty[p][n], support_best, "empty choice DP");
                    if n == 0 {
                        assert_eq!(empty[p][n], 0);
                    } else {
                        let mut closed = NONE;
                        for q in 1..=p.min(n) {
                            closed = max_opt(closed, q - 1 + most(n - q + 1, b, d));
                        }
                        assert_eq!(empty[p][n], closed, "empty choice closed form");
                    }
                    empty_cells += 1;
                }
            }
            let domain = domain_report(b, d, &table, &mut examples);
            totals_exact += exact_cells;
            totals_empty += empty_cells;
            totals_infeasible += infeasible_cells;
            rows.push(json!({
                "b": b,
                "d": d,
                "cap": CAP,
                "exact_nonempty_cells": exact_cells,
                "empty_choice_cells": empty_cells,
                "infeasible_fixed_p_cells": infeasible_cells,
                "fixed_p_formula_exact": true,
                "empty_choice_exact": true,
                "domain": domain
            }));
        }
    }
    json!({
        "grids": rows.len(),
        "b_values": B_VALUES,
        "d_values": D_VALUES,
        "cap": CAP,
        "formula": "max leaves at fixed p = p-1+most(n-p+1,b,d)",
        "minimum_n": "least(0)=0, least(1)=1, least(l)=b*l-(b-1)*ceil((l-1)/(d+1)) for l>=2",
        "totals": {
            "exact_nonempty_cells": totals_exact,
            "empty_choice_cells": totals_empty,
            "infeasible_fixed_p_cells": totals_infeasible
        },
        "rows": rows,
        "domain_reduction_examples": examples,
        "all_checks": true,
        "limits": [
            "exhaustive DP only for b=2..5, d=1..3, n<=24 and each suffix domain size 0..24",
            "each nonempty prefix is modeled by the reachable Pitch maximum most(n_i,b,d)",
            "empty groups contribute zero leaves; empty-prefix discovery is charged separately as one nonempty group"
        ]
    })
}
