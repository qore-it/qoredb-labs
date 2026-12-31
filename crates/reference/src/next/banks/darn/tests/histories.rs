use super::super::{Mask, predicted};
use super::{
    HEADER, apply_ranges, assert_compared, assert_delta, assert_predicted, frame, mask_of,
};

fn universe() -> Vec<Vec<u8>> {
    let base = vec![0u8; 1152];
    let mut changed = base.clone();
    changed[640] = 1;
    let shrink = changed[..704].to_vec();
    let mut growth = shrink.clone();
    growth.extend_from_slice(&[3u8; 456]);
    let mut far = base.clone();
    far[1100] = 4;
    vec![
        frame(1, &base),
        frame(2, &changed),
        frame(3, &shrink),
        frame(4, &growth),
        frame(5, &far),
    ]
}

fn is_zero(mask: &Mask) -> bool {
    mask.iter().all(|&byte| byte == 0)
}

#[test]
fn exhaustive_small_universe_histories_and_faults() {
    let states = universe();
    let capacity = states.iter().map(Vec::len).max().unwrap();
    let mut histories = 0usize;
    let mut clean_switches = 0usize;
    let mut delta_checks = 0usize;
    let mut unchanged = 0usize;
    let mut zero_current = 0usize;
    let mut abandonment_checks = 0usize;
    let mut abandonment_mismatch = 0usize;
    let mut omitted_damage_checks = 0usize;
    let mut repair_checks = 0usize;
    let mut pre_update_checks = 0usize;

    for state in &states {
        assert!(assert_compared(state, state).is_empty());
        assert!(is_zero(&assert_delta(&state[HEADER..], &state[HEADER..])));
        pre_update_checks += 1;
    }

    let total = states.len().pow(4);
    for code in 0..total {
        histories += 1;
        let mut value = code;
        let mut indices = [0usize; 4];
        for slot in &mut indices {
            *slot = value % states.len();
            value /= states.len();
        }
        let mut banks = [vec![0xAAu8; capacity], vec![0x55u8; capacity]];
        let first = &states[indices[0]];
        banks[0][..first.len()].copy_from_slice(first);
        let mut selected = 0usize;
        let mut selected_index = indices[0];
        let mut previous = assert_delta(&[], &first[HEADER..]);
        delta_checks += 1;

        for step in 1..4 {
            let old_frame = &states[selected_index];
            let new_frame = &states[indices[step]];
            let current = assert_delta(&old_frame[HEADER..], &new_frame[HEADER..]);
            delta_checks += 1;
            if indices[step] == selected_index {
                unchanged += 1;
            }
            if is_zero(&current) {
                zero_current += 1;
            }
            let ranges = predicted(&previous, &current, new_frame.len());
            assert_predicted(&previous, &current, new_frame.len(), &ranges);

            let inactive = 1 - selected;
            let inactive_before = banks[inactive].clone();
            let mut clean = inactive_before[..new_frame.len()].to_vec();
            apply_ranges(&mut clean, new_frame, &ranges);
            let diff = assert_compared(&clean, new_frame);
            assert!(
                diff.is_empty() && clean.as_slice() == new_frame.as_slice(),
                "clean reconstruction failed: history={indices:?} step={step}"
            );
            clean_switches += 1;

            let abandoned_frame = &states[(indices[step] + 1 + step) % states.len()];
            let mut abandoned = inactive_before.clone();
            for (i, byte) in abandoned[..new_frame.len()].iter_mut().enumerate() {
                *byte = abandoned_frame.get(i).copied().unwrap_or(0x3C);
            }
            apply_ranges(&mut abandoned[..new_frame.len()], new_frame, &ranges);
            let abandoned_diff = assert_compared(&abandoned[..new_frame.len()], new_frame);
            abandonment_checks += 1;
            if &abandoned[..new_frame.len()] != new_frame.as_slice() {
                assert!(!abandoned_diff.is_empty());
                abandonment_mismatch += 1;
            } else {
                assert!(abandoned_diff.is_empty());
            }
            apply_ranges(
                &mut abandoned[..new_frame.len()],
                new_frame,
                &abandoned_diff,
            );
            assert!(assert_compared(&abandoned[..new_frame.len()], new_frame).is_empty());
            repair_checks += usize::from(!abandoned_diff.is_empty());

            if let Some(position) = (0..new_frame.len()).rev().find(|&position| {
                !ranges
                    .iter()
                    .any(|range| range.start <= position && position < range.end)
            }) {
                let mut damaged = inactive_before.clone();
                damaged[position] = new_frame[position] ^ 0x5A;
                apply_ranges(&mut damaged[..new_frame.len()], new_frame, &ranges);
                assert_ne!(&damaged[..new_frame.len()], new_frame.as_slice());
                let damaged_diff = assert_compared(&damaged[..new_frame.len()], new_frame);
                assert!(!damaged_diff.is_empty());
                assert!(
                    damaged_diff
                        .iter()
                        .any(|range| range.start <= position && position < range.end)
                );
                apply_ranges(&mut damaged[..new_frame.len()], new_frame, &damaged_diff);
                assert!(assert_compared(&damaged[..new_frame.len()], new_frame).is_empty());
                omitted_damage_checks += 1;
            }

            banks[inactive][..new_frame.len()].copy_from_slice(&clean);
            previous = current;
            selected = inactive;
            selected_index = indices[step];
        }
    }

    assert!(clean_switches > 0);
    assert!(unchanged > 0);
    assert!(zero_current > 0);
    assert_eq!(abandonment_checks, clean_switches);
    assert!(abandonment_mismatch > 0);
    assert!(omitted_damage_checks > 0);
    assert_eq!(repair_checks, abandonment_mismatch);
    assert_eq!(
        (
            histories,
            clean_switches,
            abandonment_mismatch,
            omitted_damage_checks
        ),
        (625, 1875, 315, 1250)
    );
    println!(
        "darn tests: histories={histories} clean_switches={clean_switches} delta_checks={delta_checks} unchanged={unchanged} zero_current={zero_current} pre_update={pre_update_checks} abandonment_checks={abandonment_checks} abandonment_mismatch={abandonment_mismatch} omitted_damage={omitted_damage_checks} repairs={repair_checks}"
    );
}

#[test]
fn selected_maps_ignore_unrelated_global_masks() {
    let base = vec![0u8; 1152];
    let mut a_one = base.clone();
    a_one[640] = 1;
    let mut a_two = a_one.clone();
    a_two[1024] = 2;
    let a0 = frame(30, &base);
    let a1 = frame(31, &a_one);
    let a2 = frame(32, &a_two);
    let a_previous = assert_delta(&a0[HEADER..], &a1[HEADER..]);
    let a_current = assert_delta(&a1[HEADER..], &a2[HEADER..]);

    let mut global_masks = Vec::new();
    let mut b_state = base.clone();
    for (index, offset) in [1088usize, 1024, 640].into_iter().enumerate() {
        let old = frame(41 + index as u8, &b_state);
        b_state[offset] = (index + 1) as u8;
        let new = frame(42 + index as u8, &b_state);
        let mask = assert_delta(&old[HEADER..], &new[HEADER..]);
        assert_eq!(mask, mask_of(&[offset / 64]));
        global_masks.push(mask);
    }

    let correct = predicted(&a_previous, &a_current, a2.len());
    assert_predicted(&a_previous, &a_current, a2.len(), &correct);
    let mut good = a0.clone();
    apply_ranges(&mut good, &a2, &correct);
    assert_eq!(good, a2);

    let mut failures = 0usize;
    for global in &global_masks {
        let stale = predicted(global, &a_current, a2.len());
        assert_predicted(global, &a_current, a2.len(), &stale);
        let mut bad = a0.clone();
        apply_ranges(&mut bad, &a2, &stale);
        let diff = assert_compared(&bad, &a2);
        if bad == a2 {
            assert!(diff.is_empty());
        } else {
            assert!(!diff.is_empty());
            failures += 1;
        }
    }
    assert_eq!(failures, 2);
    println!(
        "darn tests: global_masks={} failures={failures} selected_map_page_age_checks=3",
        global_masks.len()
    );
}
