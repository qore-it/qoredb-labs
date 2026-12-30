//! Exhaustive small page-packing cuts for owners with >= floor(3b/2) old
//! entries. Counts per page are sufficient: distinct ordinal assignments
//! with the same counts have identical majority properties.

use serde_json::{Value, json};

const BMAX: usize = 5;

fn threshold(b: usize) -> usize {
    3 * b / 2
}

fn majority(fresh_count: usize, b: usize) -> bool {
    2 * fresh_count > b
}

/// First small placement with a fresh page that is not a strict majority.
fn below_example(b: usize, t: usize) -> Option<Value> {
    let n = t - 1;
    for x in 0..=n {
        for f in 0..2 {
            let p0 = x + usize::from(f == 0);
            let p1 = (n - x) + usize::from(f == 1);
            if p0 > b || p1 > b {
                continue;
            }
            let fresh = if f == 0 { p0 } else { p1 };
            if !majority(fresh, b) {
                let other = if f == 0 { p1 } else { p0 };
                return Some(json!({
                    "b": b, "threshold": t, "old_entries": n,
                    "fresh_page_members": fresh, "other_page_members": other,
                    "fresh_in_underfilled_page": fresh < b
                }));
            }
        }
    }
    None
}

fn single_owner() -> Value {
    let mut rows = Vec::new();
    let mut candidates = 0u64;
    let mut feasible = 0u64;
    let mut claim_placements = 0u64;
    let mut violations = 0u64;
    let mut fresh_full = 0u64;
    let mut fresh_under = 0u64;
    let mut counterexamples = Vec::new();
    let mut adjacency = Vec::new();

    for b in 1..=BMAX {
        let t = threshold(b);
        let mut at_min = None;
        let mut below_min = None;
        for n in 0..=2 * b {
            let mut n_candidates = 0u64;
            let mut n_feasible = 0u64;
            let mut min_fresh = usize::MAX;
            let mut max_fresh = 0usize;
            for x in 0..=n {
                for f in 0..2 {
                    n_candidates += 1;
                    let p0 = x + usize::from(f == 0);
                    let p1 = (n - x) + usize::from(f == 1);
                    if p0 > b || p1 > b {
                        continue;
                    }
                    n_feasible += 1;
                    let fresh = if f == 0 { p0 } else { p1 };
                    min_fresh = min_fresh.min(fresh);
                    max_fresh = max_fresh.max(fresh);
                    if fresh == b {
                        fresh_full += 1;
                    } else {
                        fresh_under += 1;
                    }
                    if n >= t && !majority(fresh, b) {
                        violations += 1;
                    }
                }
            }
            candidates += n_candidates;
            feasible += n_feasible;
            if n >= t && n_feasible > 0 {
                claim_placements += n_feasible;
            }
            if n >= t && n < 2 * b {
                assert!(n_feasible > 0, "threshold owner must fit two pages");
                assert!(min_fresh > b / 2, "threshold minimum fresh majority");
                if n == t {
                    assert_eq!(min_fresh, b / 2 + 1, "threshold exact minimum");
                    at_min = Some(min_fresh);
                }
            }
            if n == t - 1 && n_feasible > 0 {
                below_min = Some(min_fresh);
                if b >= 2 {
                    assert!(2 * min_fresh <= b, "one-below counterexample must exist");
                    if let Some(example) = below_example(b, t) {
                        counterexamples.push(example);
                    }
                } else {
                    assert!(majority(min_fresh, b), "b=1 has no non-majority fresh page");
                }
            }
            if n == 2 * b {
                assert_eq!(n_feasible, 0, "2b old entries cannot add a fresh member");
            }
            rows.push(json!({
                "b": b, "old_entries": n, "candidates": n_candidates,
                "feasible": n_feasible,
                "min_fresh_members": if n_feasible > 0 { Some(min_fresh) } else { None },
                "max_fresh_members": if n_feasible > 0 { Some(max_fresh) } else { None }
            }));
        }
        adjacency.push(json!({
            "b": b, "threshold": t,
            "below_min_fresh": below_min, "at_min_fresh": at_min
        }));
    }

    assert_eq!(violations, 0, "majority claim failed");
    assert!(
        fresh_full > 0 && fresh_under > 0,
        "need full and underfilled fresh cuts"
    );
    assert!(counterexamples.len() >= BMAX - 1);
    assert!(
        adjacency
            .iter()
            .any(|row| row["below_min_fresh"].as_u64().unwrap_or(0) > 0)
    );
    assert!(claim_placements > 0);

    json!({
        "b_range": [1, BMAX],
        "definition": "labeled two-page count cuts; fresh page members include the new entry",
        "candidates": candidates, "feasible_placements": feasible,
        "threshold_placements_checked": claim_placements,
        "majority_violations": violations,
        "fresh_page_full": fresh_full, "fresh_page_underfilled": fresh_under,
        "adjacent_occupancy": adjacency,
        "below_threshold_counterexamples": counterexamples,
        "rows": rows
    })
}

/// Owner placements on four labeled pages using at most two pages.
fn placements(b: usize, n: usize) -> Vec<([usize; 4], usize)> {
    let mut out = Vec::new();
    for f in 0..4 {
        if n < b {
            let mut old = [0usize; 4];
            old[f] = n;
            out.push((old, f));
        }
        for q in 0..4 {
            if q == f {
                continue;
            }
            for x in 0..=n {
                let qn = n - x;
                if qn == 0 || x + 1 > b || qn > b {
                    continue;
                }
                let mut old = [0usize; 4];
                old[f] = x;
                old[q] = qn;
                out.push((old, f));
            }
        }
    }
    out
}

struct Joint {
    candidates: u64,
    feasible: u64,
    shared_fresh_pages: u64,
    mixed_pages: u64,
    fresh_majority_violations: u64,
    full: u64,
    partial: u64,
    example: Option<Value>,
}

fn joint(b: usize, n_a: usize, n_b: usize) -> Joint {
    let pa = placements(b, n_a);
    let pb = placements(b, n_b);
    let mut result = Joint {
        candidates: 0,
        feasible: 0,
        shared_fresh_pages: 0,
        mixed_pages: 0,
        fresh_majority_violations: 0,
        full: 0,
        partial: 0,
        example: None,
    };
    for (a_old, af) in &pa {
        for (b_old, bf) in &pb {
            result.candidates += 1;
            let mut a = *a_old;
            let mut other = *b_old;
            a[*af] += 1;
            other[*bf] += 1;
            let counts: [usize; 4] = std::array::from_fn(|i| a[i] + other[i]);
            if counts.iter().any(|&n| n > b) {
                continue;
            }
            let shared = af == bf;
            let mixed = (0..4).any(|i| a[i] != 0 && other[i] != 0);
            result.fresh_majority_violations +=
                u64::from(!majority(a[*af], b)) + u64::from(!majority(other[*bf], b));
            result.full += counts.iter().filter(|&&n| n == b).count() as u64;
            result.partial += counts.iter().filter(|&&n| n > 0 && n < b).count() as u64;
            result.feasible += 1;
            if shared {
                result.shared_fresh_pages += 1;
            }
            if mixed {
                result.mixed_pages += 1;
            }
            if shared && result.example.is_none() {
                let mut pages = Vec::new();
                for page in 0..4 {
                    let at = a[page];
                    let bt = other[page];
                    if at + bt > 0 {
                        pages.push(json!({
                            "a_members": at, "b_members": bt,
                            "a_fresh": *af == page, "b_fresh": *bf == page
                        }));
                    }
                }
                result.example = Some(json!({"b": b, "old_a": n_a, "old_b": n_b, "pages": pages}));
            }
        }
    }
    result
}

fn joint_checks() -> Value {
    let mut above_cases = 0u64;
    let mut above_feasible = 0u64;
    let mut above_shared = 0u64;
    let mut above_mixed = 0u64;
    let mut above_violations = 0u64;
    let mut full_pages = 0u64;
    let mut under_pages = 0u64;

    let mut adjacent_cases = 0u64;
    let mut adjacent_feasible = 0u64;
    let mut adjacent_shared = 0u64;
    let mut adjacent_examples = Vec::new();

    for b in 1..=BMAX {
        let t = threshold(b);
        for n_a in t..=2 * b - 1 {
            for n_b in t..=2 * b - 1 {
                let j = joint(b, n_a, n_b);
                above_cases += j.candidates;
                above_feasible += j.feasible;
                above_shared += j.shared_fresh_pages;
                above_mixed += j.mixed_pages;
                above_violations += j.fresh_majority_violations;
                assert!(j.feasible > 0, "two-owner threshold placement missing");
                assert_eq!(j.shared_fresh_pages, 0, "two fresh owners shared a page");
                assert_eq!(j.mixed_pages, 0, "two threshold owners mixed a page");
                assert_eq!(j.fresh_majority_violations, 0);
                full_pages += j.full;
                under_pages += j.partial;
            }
        }
        let j = joint(b, t - 1, t);
        adjacent_cases += j.candidates;
        adjacent_feasible += j.feasible;
        adjacent_shared += j.shared_fresh_pages;
        if let Some(example) = j.example {
            adjacent_examples.push(example);
        }
    }

    assert_eq!(above_shared, 0);
    assert_eq!(above_mixed, 0);
    assert_eq!(above_violations, 0);
    assert!(above_feasible > 0);
    assert!(
        full_pages > 0 && under_pages > 0,
        "joint full and underfilled cuts"
    );
    assert!(
        adjacent_shared > 0,
        "one-below adjacent pair must allow shared fresh page"
    );

    json!({
        "above_threshold": {
            "candidate_assignments": above_cases,
            "feasible_assignments": above_feasible,
            "shared_fresh_pages": above_shared,
            "mixed_owner_pages": above_mixed,
            "fresh_majority_violations": above_violations,
            "full_page_occurrences": full_pages,
            "underfilled_page_occurrences": under_pages
        },
        "one_below_adjacent": {
            "candidate_assignments": adjacent_cases,
            "feasible_assignments": adjacent_feasible,
            "shared_fresh_pages": adjacent_shared,
            "examples": adjacent_examples
        }
    })
}

fn exempt_witness() -> Value {
    let b = 4usize;
    let n = threshold(b);
    let old_pages = n.div_ceil(b);
    let fresh_members = 1usize;
    assert!(fresh_members * 2 <= b);
    json!({
        "b": b, "threshold": b * 3 / 2, "old_entries": n,
        "old_pages_needed": old_pages, "fresh_page_members": fresh_members,
        "exempt_owner_breaks_majority": true,
        "note": "unlimited selected pages is an exemption control, not the <=2 page claim"
    })
}

pub fn verify() -> Value {
    json!({
        "single_owner": single_owner(),
        "joint": joint_checks(),
        "exempt_owner_control": exempt_witness()
    })
}
