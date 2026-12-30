//! Small correction-sector pressure checks with two unrelated b=1 gadgets.

use super::model::in_a;
use serde_json::{Value, json};

fn corrected(orientation: usize, comp: usize, suffix: usize) -> bool {
    let left = (orientation >> comp) & 1 == 0;
    left == in_a(comp, suffix)
}

fn touched_mask(orientation: usize, suffix: usize) -> u8 {
    (0..4).fold(0u8, |acc, comp| {
        if corrected(orientation, comp, suffix) {
            acc | (1 << comp)
        } else {
            acc
        }
    })
}

fn matchings(rem: u16, pairs: &mut Vec<(usize, usize)>, out: &mut Vec<Vec<(usize, usize)>>) {
    if rem == 0 {
        out.push(pairs.clone());
        return;
    }
    let first = (0..8).find(|i| rem & (1 << i) != 0).unwrap();
    let rest = rem & !(1 << first);
    for second in 0..8 {
        if rest & (1 << second) != 0 {
            pairs.push((first, second));
            matchings(rest & !(1 << second), pairs, out);
            pairs.pop();
        }
    }
}

fn different_gadget_pairs() -> Value {
    let mut touched_per_component_pair = Vec::new();
    let mut orientation_violations = 0u64;
    let mut total_touched = 0u64;
    let mut total_pairs = 0u64;
    for c1 in 0..4 {
        for c2 in 0..4 {
            let mut touched = 0u64;
            for o1 in 0..16 {
                for o2 in 0..16 {
                    let mut per_orientation = 0u64;
                    for s1 in 0..6 {
                        for s2 in 0..6 {
                            if corrected(o1, c1, s1) || corrected(o2, c2, s2) {
                                touched += 1;
                                per_orientation += 1;
                            }
                        }
                    }
                    if per_orientation != 27 {
                        orientation_violations += 1;
                    }
                }
            }
            assert_eq!(touched, 6912);
            touched_per_component_pair.push(touched);
            total_touched += touched;
            total_pairs += 9216;
        }
    }
    assert_eq!(orientation_violations, 0);
    json!({
        "states_per_gadget": 96,
        "component_pairs_checked": 16,
        "pairs_per_component_pair": 9216,
        "touched_pairs_per_component_pair": touched_per_component_pair,
        "total_pairs": total_pairs,
        "total_touched_pairs": total_touched,
        "touched_fraction_raw": [total_touched, total_pairs],
        "touched_fraction": [3, 4],
        "fixed_orientation_touched_over_36_suffix_pairs": 27,
        "orientation_pair_violations": orientation_violations
    })
}

fn free_layout() -> Value {
    let mut all = Vec::new();
    matchings(0xff, &mut Vec::new(), &mut all);
    assert_eq!(all.len(), 105);
    let mut masks = [[0u8; 6]; 16];
    for (o, row) in masks.iter_mut().enumerate() {
        for (s, value) in row.iter_mut().enumerate() {
            *value = touched_mask(o, s);
        }
    }
    let mut min_orientation_worst = usize::MAX;
    let mut max_orientation_worst = 0usize;
    let mut separate = (8, 0);
    for o1 in 0..16 {
        for o2 in 0..16 {
            let worst_single = |o: usize| masks[o].iter().map(|m| m.count_ones()).max().unwrap();
            let unpaired = worst_single(o1) + worst_single(o2);
            separate = (separate.0.min(unpaired), separate.1.max(unpaired));
            let mut best_layout = usize::MAX;
            for matching in &all {
                let mut worst = 0usize;
                for s1 in 0..6 {
                    for s2 in 0..6 {
                        let combined = u16::from(masks[o1][s1]) | (u16::from(masks[o2][s2]) << 4);
                        let mut sectors = 0usize;
                        for &(u, v) in matching {
                            if combined & ((1 << u) | (1 << v)) != 0 {
                                sectors += 1;
                            }
                        }
                        worst = worst.max(sectors);
                    }
                }
                best_layout = best_layout.min(worst);
            }
            min_orientation_worst = min_orientation_worst.min(best_layout);
            max_orientation_worst = max_orientation_worst.max(best_layout);
        }
    }
    assert_eq!(min_orientation_worst, 4);
    assert_eq!(max_orientation_worst, 4);
    assert_eq!(separate, (4, 8));
    json!({
        "decision_count": 8,
        "packed_sector_capacity": 2,
        "separated_sector_capacity": 1,
        "matchings_checked": all.len(),
        "orientation_pairs_checked": 256,
        "suffix_pairs_per_case": 36,
        "minimum_layout_worst_touched_sectors_min": min_orientation_worst,
        "minimum_layout_worst_touched_sectors_max": max_orientation_worst,
        "packed_sectors": 4,
        "separated_sectors": 8,
        "cross_gadget_expected_touched_sectors": 3,
        "separated_expected_touched_sectors": 4,
        "packed_worst_touched_sectors": 4,
        "separated_min_and_max_worst": separate
    })
}

fn controls() -> Value {
    let mut one = [0u64; 4];
    let mut wide_narrow = 0u64;
    let mut prepaid_hits = 0u64;
    for o in 0..16 {
        for s in 0..6 {
            for (comp, count) in one.iter_mut().enumerate() {
                if corrected(o, comp, s) {
                    *count += 1;
                }
            }
            if corrected(o, 0, s) {
                wide_narrow += 1;
            }
            if corrected(o, 0, s) && corrected(o, 1, s) {
                prepaid_hits += 1;
            }
        }
    }
    assert_eq!(one, [48; 4]);
    assert_eq!(wide_narrow, 48);
    assert_eq!(prepaid_hits, 24);
    let mut same_side = [0u64; 2];
    let mut opposite = [0u64; 2];
    for comp in 0..4 {
        for other in 0..4 {
            if comp == other {
                continue;
            }
            for o in 0..16 {
                for s in 0..6 {
                    let touched = corrected(o, comp, s) || corrected(o, other, s);
                    let equal = ((o >> comp) & 1) == ((o >> other) & 1);
                    let target = if equal { &mut same_side } else { &mut opposite };
                    target[1] += 1;
                    if touched {
                        target[0] += 1;
                    }
                }
            }
        }
    }
    assert_eq!(same_side, [480, 576]);
    assert_eq!(opposite, [384, 576]);
    json!({
        "single_narrow_decision": {"corrected": 48, "states": 96, "fraction": [1, 2]},
        "separated_one_gadget_decision": {"corrected": 48, "states": 96, "fraction": [1, 2]},
        "same_gadget_distinct_components": {
            "same_orientation_side": {"touched": same_side[0], "cases": same_side[1], "fraction": [5, 6]},
            "opposite_orientation_side": {"touched": opposite[0], "cases": opposite[1], "fraction": [2, 3]}
        },
        "wide_counterexample": {
            "wide_plus_narrow": {"touched": wide_narrow, "cases": 96, "fraction": [1, 2]},
            "wide_plus_wide": {"touched": 0, "cases": 96, "fraction": [0, 1]}
        },
        "two_wrong_one_prepaid": {"both_wrong":prepaid_hits,"cases":96,
            "new_page_still_required":prepaid_hits},
        "charge_domain": "old_prefix_decisions_only",
        "late_suffix_choices_counted": 0,
        "late_encoding_transferred_counts": 0
    })
}

pub fn report() -> Value {
    json!({
        "b": 1,
        "different_gadget_pair": different_gadget_pairs(),
        "free_layout": free_layout(),
        "controls": controls()
    })
}
