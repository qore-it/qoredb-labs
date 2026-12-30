//! Crafted full-ID replay across high prefixes: active bursts, singleton, empty.

use super::owner::{
    Direction, Full, Kind, Owner, SUFFIX_MAX, full, prefix_of, slot_changes, spacing_ok, suffix_of,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) const PREFIX_A: u32 = 0x8000_0000;
pub(super) const PREFIX_EMPTY: u32 = 0x9000_0000;
pub(super) const PREFIX_B: u32 = 0xA000_0000;
pub(super) const PREFIX_SINGLE: u32 = 0xB000_0000;
pub(super) const VACANCIES: usize = 4;
pub(super) const SEED_STEP: u128 = 64;
pub(super) const FRESH_STEP: u128 = 8;
pub(super) const OPEN_OFFSET: u128 = 32;

fn small(v: u128) -> u64 {
    assert!(v <= u64::MAX as u128);
    v as u64
}

fn hex(id: Full) -> String {
    format!("{id:032x}")
}

pub(super) fn full_leaves(d: usize) -> usize {
    1 + (VACANCIES - 1) * (2 * d - 1)
}

pub(super) fn opening_targets(d: usize) -> Vec<usize> {
    let leaves = full_leaves(d);
    (0..VACANCIES)
        .map(|m| leaves - 1 - m * (2 * d - 1))
        .collect()
}

pub(super) fn seed_suffixes(b: usize, d: usize) -> Vec<u128> {
    let count = full_leaves(d) * b;
    (0..count).map(|j| j as u128 * SEED_STEP).collect()
}

pub(super) fn fresh_offsets(b: usize) -> Vec<u128> {
    (1..b).map(|step| (b - step) as u128 * FRESH_STEP).collect()
}

pub(super) fn open_shape(owner: &mut Owner, b: usize, d: usize) -> (Vec<usize>, Vec<u128>, usize) {
    let targets = opening_targets(d);
    let mut openings = Vec::new();
    let mut changed_total = 0;
    for &target in &targets {
        let keys = owner.sorted_keys(target);
        assert_eq!(keys.len(), b, "opening target full");
        let old_max = suffix_of(*keys.last().expect("max"));
        let opening = old_max + OPEN_OFFSET;
        if target + 1 < owner.occupancy().len() {
            let next_min = suffix_of(owner.sorted_keys(target + 1)[0]);
            assert!(opening > old_max && opening < next_min, "opening gap");
        }
        let id = full(owner.prefix(), opening);
        assert!(!owner.lookup(id));
        let before = keys.clone();
        let out = owner.insert(id);
        assert_eq!(out.target, target);
        assert_eq!(
            out.kind,
            Kind::Birth {
                pass_incoming: true
            }
        );
        assert_eq!(out.changed_slots, 1);
        assert_eq!(out.crossed_cuts, 1);
        assert_eq!(owner.sorted_keys(target), before, "pass keeps target");
        changed_total += out.changed_slots;
        openings.push(opening);
    }
    let occ = owner.occupancy();
    let partials: Vec<usize> = occ
        .iter()
        .enumerate()
        .filter_map(|(idx, &count)| (usize::from(count) < b).then_some(idx))
        .collect();
    assert_eq!(partials.len(), VACANCIES);
    assert!(partials.iter().all(|&idx| occ[idx] == 1));
    for pair in partials.windows(2) {
        assert_eq!(pair[1] - pair[0], 2 * d, "regular 2d vacancy spacing");
    }
    (partials, openings, changed_total)
}

pub(super) fn run_burst(owner: &mut Owner, b: usize, d: usize) -> Value {
    let leaves = full_leaves(d);
    assert_eq!(owner.occupancy(), vec![b as u8; leaves]);
    let (partials, openings, opening_changed) = open_shape(owner, b, d);
    let occ = owner.occupancy();
    let dest = *partials.last().expect("rightmost vacancy");
    let target = dest - d;
    assert_eq!(usize::from(occ[target]), b);
    assert!((target + 1..dest).all(|idx| usize::from(occ[idx]) == b));
    let original = owner.sorted_keys(target);
    assert_eq!(original.len(), b);
    let original_min = suffix_of(original[0]);
    let original_second = suffix_of(original[1]);
    assert!(original_min < original_second);
    let mut fresh_suffixes = Vec::new();
    let mut steps = Vec::new();
    let mut changed_total = 0;
    for (step, offset) in (1..b).zip(fresh_offsets(b)) {
        let fresh = original_min + offset;
        assert!(fresh > original_min && fresh < original_second);
        let current = owner.sorted_keys(target);
        let cur_min = suffix_of(current[0]);
        let cur_second = suffix_of(current[1]);
        assert!(fresh > cur_min && fresh < cur_second, "working interior");
        let id = full(owner.prefix(), fresh);
        let before = owner.clone();
        let before_occ = before.occupancy();
        let out = owner.insert(id);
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
        assert_eq!(out.changed_slots, d + 1, "exact changed slots");
        assert_eq!(out.crossed_cuts, d);
        assert_eq!(slot_changes(&before, owner), d + 1);
        let after_occ = owner.occupancy();
        for (idx, (&old, &new)) in before_occ.iter().zip(&after_occ).enumerate() {
            let expected = if idx == dest { old + 1 } else { old };
            assert_eq!(new, expected, "occupancy delta");
        }
        assert!((target..dest).all(|idx| usize::from(after_occ[idx]) == b));
        assert!(spacing_ok(&after_occ, b, d));
        let after_keys = owner.sorted_keys(target);
        assert!(after_keys.contains(&id));
        assert_eq!(suffix_of(after_keys[0]), original_min);
        fresh_suffixes.push(fresh);
        changed_total += out.changed_slots;
        steps.push(json!({
            "step": step,
            "rank_suffix": small(fresh),
            "changed_slots": out.changed_slots,
            "crossed_cuts": out.crossed_cuts,
            "dest_count": after_occ[dest]
        }));
    }
    assert_eq!(usize::from(owner.occupancy()[dest]), b);
    assert_eq!(changed_total, (b - 1) * (d + 1));
    let final_occ = owner.occupancy();
    let remaining: Vec<usize> = final_occ
        .iter()
        .enumerate()
        .filter_map(|(idx, &count)| (usize::from(count) < b).then_some(idx))
        .collect();
    assert_eq!(remaining.len(), VACANCIES - 1);
    assert!(spacing_ok(&final_occ, b, d));
    let target_keys = owner.sorted_keys(target);
    let mut expected_target = vec![original_min];
    expected_target.extend(&fresh_suffixes);
    expected_target.sort_unstable();
    let actual_target: Vec<u128> = target_keys.iter().map(|id| suffix_of(*id)).collect();
    assert_eq!(actual_target, expected_target);
    assert_eq!(owner.len(), leaves * b + VACANCIES + (b - 1));
    json!({
        "seed_full_leaves": leaves,
        "decreasing_old_targets": opening_targets(d),
        "opening_suffixes": openings.iter().map(|s| small(*s)).collect::<Vec<_>>(),
        "opening_changed_slots": opening_changed,
        "final_vacancy_positions": partials,
        "vacancy_spacing_leaves": 2 * d,
        "opening_step_leaves": 2 * d - 1,
        "chosen_vacancy": dest,
        "target": target,
        "target_vacancy_distance": d,
        "fresh_suffixes": fresh_suffixes.iter().map(|s| small(*s)).collect::<Vec<_>>(),
        "fills": steps,
        "total_changed_slots": changed_total,
        "final_occupancy": final_occ,
        "remaining_partials": remaining.len(),
        "all_checks": true
    })
}

fn suffix_extremes(owner: &Owner) -> Option<(u128, u128)> {
    let keys = owner.keys();
    let min = keys.iter().map(|id| suffix_of(*id)).min()?;
    let max = keys.iter().map(|id| suffix_of(*id)).max()?;
    Some((min, max))
}

fn conditional_extremes(owner: &Owner) -> BTreeSet<(u128, u128)> {
    (0..owner.occupancy().len())
        .map(|idx| {
            let keys = owner.sorted_keys(idx);
            let suffixes: Vec<u128> = keys.iter().map(|id| suffix_of(*id)).collect();
            (
                *suffixes.iter().min().expect("min"),
                *suffixes.iter().max().expect("max"),
            )
        })
        .collect()
}

fn leaf_suffix_shape(owner: &Owner) -> Vec<Vec<u128>> {
    (0..owner.occupancy().len())
        .map(|idx| {
            owner
                .sorted_keys(idx)
                .iter()
                .map(|id| suffix_of(*id))
                .collect()
        })
        .collect()
}

fn case(b: usize, d: usize) -> Value {
    assert!(SEED_STEP >= 4 * b as u128);
    assert!((b - 1) as u128 * FRESH_STEP < SEED_STEP);
    const { assert!(OPEN_OFFSET > 0 && OPEN_OFFSET < SEED_STEP) };
    let suffixes = seed_suffixes(b, d);
    let mut active_a = Owner::new(PREFIX_A, b, d);
    let empty = Owner::new(PREFIX_EMPTY, b, d);
    let mut active_b = Owner::new(PREFIX_B, b, d);
    let mut singleton = Owner::new(PREFIX_SINGLE, b, d);

    let seeds_a: Vec<Full> = suffixes.iter().map(|&s| full(PREFIX_A, s)).collect();
    let seeds_b: Vec<Full> = suffixes.iter().map(|&s| full(PREFIX_B, s)).collect();
    let singleton_id = full(PREFIX_SINGLE, SUFFIX_MAX);
    let mut ordered = Vec::new();
    ordered.extend(&seeds_a);
    ordered.extend(&seeds_b);
    ordered.push(singleton_id);
    let mut sorted = ordered.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, ordered, "ordered into high prefixes");
    assert!(sorted.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(sorted.iter().all(|id| prefix_of(*id) >= 0x8000_0000));
    let groups: Vec<(u32, usize)> = {
        let mut out: Vec<(u32, usize)> = Vec::new();
        for id in &sorted {
            let prefix = prefix_of(*id);
            if let Some(last) = out.last_mut()
                && last.0 == prefix
            {
                last.1 += 1;
                continue;
            }
            out.push((prefix, 1));
        }
        out
    };
    assert_eq!(
        groups,
        vec![
            (PREFIX_A, suffixes.len()),
            (PREFIX_B, suffixes.len()),
            (PREFIX_SINGLE, 1)
        ]
    );
    assert!(full(PREFIX_EMPTY, 0) > *seeds_a.last().expect("A max"));
    assert!(
        full(PREFIX_EMPTY, SUFFIX_MAX) < *seeds_b.first().expect("B min"),
        "empty prefix range between active owners"
    );

    for &id in &ordered {
        let out = match prefix_of(id) {
            PREFIX_A => active_a.insert(id),
            PREFIX_B => active_b.insert(id),
            PREFIX_SINGLE => singleton.insert(id),
            _ => panic!("unexpected prefix"),
        };
        assert!(out.changed_slots <= d + 1);
    }
    let expected_seed_occ = vec![b as u8; full_leaves(d)];
    assert_eq!(active_a.occupancy(), expected_seed_occ);
    assert_eq!(active_b.occupancy(), expected_seed_occ);
    assert_eq!(singleton.occupancy(), vec![1]);
    assert!(empty.occupancy().is_empty());

    let empty_before = empty.clone();
    let singleton_before = singleton.clone();
    let burst_a = run_burst(&mut active_a, b, d);
    assert!(empty == empty_before && singleton == singleton_before);
    let active_a_after = active_a.clone();
    let burst_b = run_burst(&mut active_b, b, d);
    assert!(active_a == active_a_after, "no cross-owner change");
    assert!(empty == empty_before && singleton == singleton_before);

    assert_ne!(active_a.prefix(), active_b.prefix());
    assert_eq!(active_a.occupancy(), active_b.occupancy());
    assert_eq!(
        leaf_suffix_shape(&active_a),
        leaf_suffix_shape(&active_b),
        "same suffix layout in different prefixes"
    );
    let keys_a: BTreeSet<Full> = active_a.keys().into_iter().collect();
    let keys_b: BTreeSet<Full> = active_b.keys().into_iter().collect();
    assert!(keys_a.is_disjoint(&keys_b), "same suffix distinct full IDs");
    assert!(keys_a.iter().all(|id| active_a.lookup(*id)));
    assert!(keys_b.iter().all(|id| active_b.lookup(*id)));

    assert!(!empty.lookup(full(PREFIX_EMPTY, 0)));
    assert!(!empty.lookup(full(PREFIX_EMPTY, suffixes[0])));
    let probe = full(PREFIX_EMPTY, suffixes[0]);
    assert!(!active_a.lookup(probe) && !active_b.lookup(probe));
    assert!(
        !active_a
            .keys()
            .iter()
            .any(|id| prefix_of(*id) == PREFIX_EMPTY)
    );
    assert!(
        !active_b
            .keys()
            .iter()
            .any(|id| prefix_of(*id) == PREFIX_EMPTY)
    );

    let ext_a = suffix_extremes(&active_a);
    let ext_b = suffix_extremes(&active_b);
    let ext_empty = suffix_extremes(&empty);
    let ext_single = suffix_extremes(&singleton);
    assert_eq!(ext_a, ext_b);
    assert_eq!(ext_a.map(|(min, _)| min), Some(0));
    assert_eq!(ext_single, Some((SUFFIX_MAX, SUFFIX_MAX)));
    assert_eq!(ext_empty, None);
    let active_max = ext_a.expect("active extremes").1;
    assert!(active_max < SUFFIX_MAX);
    assert_eq!(
        conditional_extremes(&active_a),
        conditional_extremes(&active_b)
    );
    assert!(conditional_extremes(&singleton) == BTreeSet::from([(SUFFIX_MAX, SUFFIX_MAX)]));

    let all_active: Vec<Full> = active_a.keys().into_iter().chain(active_b.keys()).collect();
    assert!(all_active.iter().all(|id| suffix_of(*id) < SUFFIX_MAX));
    assert!(all_active.iter().all(|id| prefix_of(*id) >= 0x8000_0000));
    assert!(
        suffixes
            .windows(2)
            .all(|pair| pair[1] - pair[0] == SEED_STEP)
    );

    json!({
        "b": b,
        "d": d,
        "prefixes": {
            "active_a": format!("{PREFIX_A:#010x}"),
            "empty": format!("{PREFIX_EMPTY:#010x}"),
            "active_b": format!("{PREFIX_B:#010x}"),
            "singleton": format!("{PREFIX_SINGLE:#010x}")
        },
        "ordered_prefix_groups": groups.iter().map(|(p, n)| json!({
            "prefix": format!("{p:#010x}"), "count": n
        })).collect::<Vec<_>>(),
        "first_full_id": hex(*sorted.first().expect("seed")),
        "singleton_full_id": hex(singleton_id),
        "empty_range_between_active": true,
        "burst_a": burst_a,
        "burst_b": burst_b,
        "active_equal_suffix_shape": true,
        "same_suffix_different_prefix_disjoint": true,
        "no_leakage_across_empty": true,
        "conditional_suffix_extremes": {
            "active": [small(ext_a.expect("A extrema").0), small(active_max)],
            "singleton": SUFFIX_MAX.to_string(),
            "empty": Value::Null,
            "active_max_below_suffix_max": true,
            "per_leaf_conditional_equal": true
        },
        "gap_embedding": {
            "prefix_bits": PREFIX_SHIFT_BITS,
            "suffix_bits": 96,
            "seed_step": SEED_STEP as u64,
            "fresh_step": FRESH_STEP as u64,
            "open_offset": OPEN_OFFSET as u64,
            "seed_step_ge_4b": true,
            "fits_128_bits": true,
            "suffix_domain_max": SUFFIX_MAX.to_string(),
            "initial_seed_min": small(*suffixes.first().expect("seed min")),
            "initial_seed_max": small(*suffixes.last().expect("seed max"))
        },
        "all_checks": true
    })
}

const PREFIX_SHIFT_BITS: u32 = 32;

pub fn report() -> Value {
    let mut rows = Vec::new();
    for b in 3..=5 {
        for d in 1..=3 {
            rows.push(case(b, d));
        }
    }
    json!({
        "cases": rows.len(),
        "b_values": [3, 4, 5],
        "d_values": [1, 2, 3],
        "roles": ["active_a", "empty", "active_b", "singleton"],
        "rows": rows,
        "all_checks": true
    })
}
