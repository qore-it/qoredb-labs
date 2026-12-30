//! Regular 2d+1 leaf vacancies built from increasing full leaves, then one
//! vacancy filled from a target d leaves left with b-1 keys between the
//! target's original first and second smallest names.

use super::model::{Direction, Kind, spacing_ok};
use super::scope::Scope;
use serde_json::{Value, json};

fn row(b: usize, d: usize, tie: bool) -> Value {
    let vacancies = 4usize;
    let gap = 2 * d + usize::from(!tie);
    let full_leaves = 1 + (vacancies - 1) * (gap - 1);
    let mut scope = Scope::new(b, d);
    for rank in 0..full_leaves * b {
        let out = scope.insert_rank(rank);
        assert!(out.changed_slots <= d + 1);
    }
    let occ = scope.occupancy();
    assert_eq!(occ.len(), full_leaves);
    assert!(occ.iter().all(|&c| usize::from(c) == b));

    let targets: Vec<usize> = (0..vacancies)
        .map(|m| full_leaves - 1 - m * (gap - 1))
        .collect();
    for &target in &targets {
        let rank = scope.sorted_keys(target)[b - 1].order as usize + 1;
        let out = scope.insert_rank(rank);
        assert_eq!(out.target, target);
        assert!(matches!(out.kind, Kind::Birth { .. }));
        assert!(out.changed_slots <= 2 && out.changed_slots <= d + 1);
        assert!(spacing_ok(&out.new_occ, b, d));
    }
    let occ = scope.occupancy();
    assert_eq!(occ.len(), full_leaves + vacancies);
    let (partials, partial_positions): (Vec<u8>, Vec<usize>) = occ
        .iter()
        .enumerate()
        .filter_map(|(idx, &c)| (usize::from(c) < b).then_some((c, idx)))
        .unzip();
    assert_eq!(partial_positions.len(), vacancies);
    assert!(partials.iter().all(|&c| c == 1));
    for pair in partial_positions.windows(2) {
        assert_eq!(pair[1] - pair[0], gap, "regular vacancy spacing");
    }
    assert!(
        occ.iter()
            .enumerate()
            .all(|(idx, &c)| { partial_positions.contains(&idx) || usize::from(c) == b })
    );

    let dest = *partial_positions.last().expect("rightmost vacancy");
    let target = dest - d;
    assert!(usize::from(occ[target]) == b);
    assert!((target + 1..dest).all(|idx| usize::from(occ[idx]) == b));
    assert!(!partial_positions.contains(&target));

    let original = scope.sorted_keys(target);
    assert_eq!(original.len(), b);
    let original_min = original[0];
    let original_second = original[1];
    let mut fills = Vec::new();
    let mut total_changed = 0usize;
    let mut inserted_ids = Vec::new();
    for step in 1..=b - 1 {
        let keys = scope.sorted_keys(target);
        assert_eq!(keys.len(), b);
        assert_eq!(keys[0].id, original_min.id);
        let min_order = keys[0].order;
        let second_before = keys
            .iter()
            .find(|key| key.id == original_second.id)
            .expect("original second smallest still in target before fill");
        let rank = min_order as usize + 1;
        assert!(rank > min_order as usize);
        assert!(
            rank <= second_before.order as usize,
            "inserted rank is not below original second smallest"
        );
        let before_occ = scope.occupancy();
        let out = scope.insert_rank(rank);
        assert_eq!(out.target, target);
        assert_eq!(
            out.kind,
            Kind::Carry {
                direction: Direction::Right,
                distance: d,
                dest,
                tie,
                pass_incoming: false
            }
        );
        assert_eq!(out.changed_slots, d + 1, "exact changed slots per step");
        assert_eq!(out.crossed_cuts, d);
        let after_occ = scope.occupancy();
        assert_eq!(
            usize::from(after_occ[dest]),
            usize::from(before_occ[dest]) + 1
        );
        assert!(after_occ[target..dest].iter().all(|&v| usize::from(v) == b));
        assert!(spacing_ok(&after_occ, b, d));
        let after_keys = scope.sorted_keys(target);
        assert_eq!(after_keys[0].id, original_min.id);
        let inserted = after_keys
            .iter()
            .find(|key| key.id == out.inserted.id)
            .expect("inserted key in target");
        assert!(inserted.order > original_min.order);
        let second_after = after_keys.iter().find(|key| key.id == original_second.id);
        if let Some(second) = second_after {
            assert!(inserted.order < second.order);
        } else {
            assert_eq!(step, b - 1);
            let shifted = scope.sorted_keys(target + 1);
            let second = shifted
                .iter()
                .find(|key| key.id == original_second.id)
                .expect("evicted original second moved one leaf right");
            assert!(inserted.order < second.order);
        }
        let (members, gaps) = scope.check_state();
        assert!(members > 0 && gaps > 0);
        total_changed += out.changed_slots;
        inserted_ids.push(out.inserted.id);
        fills.push(json!({
            "step": step,
            "rank": rank,
            "original_min_order": min_order,
            "original_second_order_before": second_before.order,
            "inserted_order": out.inserted.order,
            "changed_slots": out.changed_slots,
            "crossed_cuts": out.crossed_cuts,
            "vacancy_count_after": after_occ[dest],
            "original_second_in_target_after": second_after.is_some(),
            "between_original_first_and_second": true
        }));
    }
    let final_occ = scope.occupancy();
    assert_eq!(usize::from(final_occ[dest]), b);
    assert_eq!(total_changed, (b - 1) * (d + 1));
    assert!(inserted_ids.len() == b - 1);
    let final_keys = scope.sorted_keys(target);
    assert_eq!(final_keys.len(), b);
    assert!(final_keys.iter().any(|key| key.id == original_min.id));
    assert_eq!(
        final_keys
            .iter()
            .filter(|key| inserted_ids.contains(&key.id))
            .count(),
        b - 1
    );
    let remaining_partials: Vec<usize> = final_occ
        .iter()
        .enumerate()
        .filter_map(|(idx, &c)| (usize::from(c) < b).then_some(idx))
        .collect();
    assert_eq!(remaining_partials.len(), vacancies - 1);
    assert!(spacing_ok(&final_occ, b, d));
    json!({
        "b": b, "d": d,
        "full_leaves_built": full_leaves,
        "decreasing_old_targets": targets,
        "final_vacancy_positions": partial_positions,
        "vacancy_spacing_leaves": gap,
        "full_leaves_between_vacancies": gap-1,
        "tie": tie,
        "chosen_vacancy": dest,
        "target": target,
        "target_to_vacancy_distance": d,
        "fills": fills,
        "max_changed_slots_per_fill": d + 1,
        "total_changed_slots": total_changed,
        "bound_per_fill": d + 1,
        "exact_changed_slots_per_fill": true,
        "final_vacancy_full": true,
        "remaining_partials": remaining_partials.len(),
        "all_checks": true
    })
}

pub fn report() -> Value {
    let mut rows = Vec::new();
    for b in 2..=5 {
        for d in 1..=3 {
            rows.push(row(b, d, false));
            rows.push(row(b, d, true));
        }
    }
    json!({
        "cases": rows.len(),
        "construction": "increasing full leaves; open right siblings at old full indices decreasing every 2d or 2d-1; fill rightmost vacancy from target d leaves left b-1 times",
        "rows": rows,
        "all_checks": true
    })
}
