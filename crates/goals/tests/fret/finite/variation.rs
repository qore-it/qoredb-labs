//! Finite lower check: vary adjacent cut pairs, keep future coordinates fixed.

use super::owner::{Direction, Kind, Owner, full, slot_changes, spacing_ok, suffix_of};
use super::replay::{fresh_offsets, open_shape, seed_suffixes};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const PREFIX: u32 = 0x8000_0000;
const PAIRS: usize = 4;

fn case(b: usize, d: usize) -> Value {
    let mut shape = Owner::new(PREFIX, b, d);
    for suffix in seed_suffixes(b, d) {
        shape.insert(full(PREFIX, suffix));
    }
    let (partials, _, _) = open_shape(&mut shape, b, d);
    let occ = shape.occupancy();
    let leaves = occ.len();
    assert!(leaves >= 2 * PAIRS);
    let dest = *partials.last().expect("rightmost vacancy");
    let target = dest - d;
    let original = shape.sorted_keys(target);
    let original_min = suffix_of(original[0]);
    let original_second = suffix_of(original[1]);
    let fresh_orig: Vec<u128> = fresh_offsets(b)
        .iter()
        .map(|offset| original_min + offset)
        .collect();
    assert!(
        fresh_orig
            .iter()
            .all(|&fresh| fresh > original_min && fresh < original_second)
    );

    let pairs: Vec<(u128, u128)> = (0..PAIRS)
        .map(|j| {
            let left_leaf = 2 * j;
            let right_leaf = left_leaf + 1;
            let left = suffix_of(*shape.sorted_keys(left_leaf).last().expect("left max"));
            let right = suffix_of(shape.sorted_keys(right_leaf)[0]);
            assert!(left < right);
            (left, right)
        })
        .collect();
    let unique: BTreeSet<u128> = pairs.iter().flat_map(|pair| [pair.0, pair.1]).collect();
    assert_eq!(unique.len(), 2 * PAIRS, "disjoint adjacent pairs");
    for (j, &(left, right)) in pairs.iter().enumerate() {
        let l = 2 * j;
        let r = l + 1;
        assert!(suffix_of(*shape.sorted_keys(l).last().expect("lmax")) == left);
        assert!(suffix_of(shape.sorted_keys(r)[0]) == right);
    }

    let coord = |word: usize, suffix: u128| -> u128 {
        for (j, &(left, right)) in pairs.iter().enumerate() {
            if suffix == left {
                return left * 4 + 2 * ((word >> j) & 1) as u128;
            }
            if suffix == right {
                return left * 4 + 2 * ((word >> j) & 1) as u128 + 1;
            }
        }
        suffix * 4
    };

    let histories = 1usize << PAIRS;
    let mut signatures: BTreeSet<Vec<u128>> = BTreeSet::new();
    let mut fixed_fresh: Option<Vec<u128>> = None;
    let mut total_changed = 0usize;
    for word in 0..histories {
        let mut q = shape.clone();
        q.map_suffixes(|suffix| coord(word, suffix));
        assert_eq!(q.occupancy(), occ);
        for (j, &(left, _)) in pairs.iter().enumerate() {
            let left_mapped = left * 4 + 2 * ((word >> j) & 1) as u128;
            let right_mapped = left_mapped + 1;
            let l = 2 * j;
            let r = l + 1;
            let left_keys = q.sorted_keys(l);
            let right_keys = q.sorted_keys(r);
            assert_eq!(suffix_of(*left_keys.last().expect("lmax")), left_mapped);
            assert_eq!(suffix_of(right_keys[0]), right_mapped);
        }
        let signature: Vec<u128> = (0..leaves)
            .map(|idx| suffix_of(q.sorted_keys(idx)[0]))
            .collect();
        assert!(signatures.insert(signature), "distinct cut vectors");

        let fresh: Vec<u128> = fresh_orig.iter().map(|&s| coord(word, s)).collect();
        if let Some(previous) = &fixed_fresh {
            assert_eq!(previous, &fresh, "future coordinates kept fixed");
        } else {
            fixed_fresh = Some(fresh.clone());
        }

        for &fresh_suffix in &fresh {
            let current = q.sorted_keys(target);
            let cur_min = suffix_of(current[0]);
            let cur_second = suffix_of(current[1]);
            assert!(fresh_suffix > cur_min && fresh_suffix < cur_second);
            let before = q.clone();
            let before_occ = before.occupancy();
            let out = q.insert(full(PREFIX, fresh_suffix));
            assert_eq!(out.target, target);
            assert_eq!(
                out.kind,
                Kind::Carry {
                    direction: Direction::Right,
                    distance: d,
                    dest,
                    tie: true,
                    pass_incoming: false
                }
            );
            assert_eq!(out.changed_slots, d + 1);
            assert_eq!(out.crossed_cuts, d);
            assert_eq!(slot_changes(&before, &q), d + 1);
            let after_occ = q.occupancy();
            assert_eq!(after_occ[dest], before_occ[dest] + 1);
            assert!((target..dest).all(|idx| usize::from(after_occ[idx]) == b));
            assert!(spacing_ok(&after_occ, b, d));
            total_changed += out.changed_slots;
        }
        assert_eq!(usize::from(q.occupancy()[dest]), b);
        assert_eq!(q.len(), shape.len() + (b - 1));
    }
    assert_eq!(signatures.len(), histories);
    assert_eq!(total_changed, histories * (b - 1) * (d + 1));
    json!({
        "b": b,
        "d": d,
        "adjacent_pairs": PAIRS,
        "histories": histories,
        "distinct_cut_vectors": signatures.len(),
        "fixed_future_coordinates": true,
        "changed_slots": total_changed,
        "all_checks": true
    })
}

pub fn report() -> Value {
    let mut rows = Vec::new();
    for b in 3..=5 {
        for d in 1..=3 {
            rows.push(case(b, d));
        }
    }
    json!({
        "cases": rows.len(),
        "variant": "adjacent full-leaf cut pairs varied independently; future fresh coordinates fixed",
        "rows": rows,
        "all_checks": true
    })
}
