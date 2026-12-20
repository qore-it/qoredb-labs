//! Differential history check between generated sender protocols and real ordered certification.

#[path = "preorder/support.rs"]
mod support;

use qoredb_goals::synthesis::certification::{Shape, generate, orders, participant};
use support::{Kind, run_case, split_states};

#[test]
fn cross_matches_all_permutations_on_mixed_base_assignments() {
    let split = [126, 127];
    let protocol = generate(Shape::Cross, split).unwrap();
    let perms = orders();
    assert_eq!(
        perms
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        24
    );
    let bases = [
        [0, 0, 0, 0],
        [1, 2, 1, 2],
        [2, 0, 1, 0],
        [0, 1, 0, 2],
        [1, 2, 2, 1],
    ];
    let mut failures = vec![];
    for (bi, &states) in bases.iter().enumerate() {
        let (left_state, right_state) = split_states(split, states);
        for (pi, &order) in perms.iter().enumerate() {
            let variant = (bi + pi) % 4;
            let left = protocol.left(left_state).unwrap();
            let right = protocol.right(right_state).unwrap();
            let predicted = protocol.resolve(left, right, order).unwrap();
            if let Err(e) = run_case(Kind::Cross, states, order, variant, None, predicted) {
                failures.push(format!("base {bi} perm {pi}: {e}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} cross case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn independent_and_hot_deterministic_cases_match() {
    let mut failures = vec![];
    let independent = generate(Shape::Independent, [126, 127]).unwrap();
    let independent_cases = [
        ([0, 0, 0, 0], [3, 1, 0, 2], 0),
        ([1, 0, 2, 0], [0, 1, 2, 3], 1),
        ([2, 1, 2, 1], [2, 3, 1, 0], 2),
    ];
    for (i, (states, order, variant)) in independent_cases.into_iter().enumerate() {
        let left = independent.left([states[0], states[1]]).unwrap();
        let right = independent.right([states[2], states[3]]).unwrap();
        let predicted = independent.resolve(left, right, order).unwrap();
        if let Err(e) = run_case(Kind::Independent, states, order, variant, None, predicted) {
            failures.push(format!("independent case {i}: {e}"));
        }
    }
    let hot = generate(Shape::Hot, [126, 127]).unwrap();
    let hot_cases = [
        ([0, 0, 0, 0], [2, 0, 3, 1], 0),
        ([1, 0, 0, 0], [1, 2, 3, 0], 1),
        ([0, 1, 2, 1], [3, 0, 2, 1], 2),
        ([2, 0, 0, 0], [0, 1, 2, 3], 3),
    ];
    for (i, (states, order, variant)) in hot_cases.into_iter().enumerate() {
        let left = hot.left([states[0], states[1]]).unwrap();
        let right = hot.right([states[2], states[3]]).unwrap();
        let predicted = hot.resolve(left, right, order).unwrap();
        if let Err(e) = run_case(Kind::Hot, states, order, variant, None, predicted) {
            failures.push(format!("hot case {i}: {e}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} independent/hot case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn loss_of_a_responding_member_preserves_results() {
    let mut failures = vec![];
    let cross = generate(Shape::Cross, [126, 127]).unwrap();
    let cross_losses = [
        ([1, 2, 1, 2], [3, 0, 2, 1], 1, 1u8),
        ([0, 1, 0, 2], [1, 3, 0, 2], 2, 2u8),
        ([1, 2, 2, 1], [2, 1, 3, 0], 3, 4u8),
    ];
    for (i, (states, order, variant, mask)) in cross_losses.into_iter().enumerate() {
        let left = cross.left([states[0], states[1]]).unwrap();
        let right = cross.right([states[2], states[3]]).unwrap();
        let predicted = cross.resolve(left, right, order).unwrap();
        if let Err(e) = run_case(Kind::Cross, states, order, variant, Some(mask), predicted) {
            failures.push(format!("cross loss {mask} case {i}: {e}"));
        }
    }
    let independent = generate(Shape::Independent, [126, 127]).unwrap();
    let states = [1, 0, 2, 0];
    let order = [0, 1, 2, 3];
    let left = independent.left([states[0], states[1]]).unwrap();
    let right = independent.right([states[2], states[3]]).unwrap();
    let predicted = independent.resolve(left, right, order).unwrap();
    if let Err(e) = run_case(Kind::Independent, states, order, 0, Some(1), predicted) {
        failures.push(format!("independent loss: {e}"));
    }
    let hot = generate(Shape::Hot, [126, 127]).unwrap();
    let states = [0, 1, 2, 1];
    let order = [1, 3, 0, 2];
    let left = hot.left([states[0], states[1]]).unwrap();
    let right = hot.right([states[2], states[3]]).unwrap();
    let predicted = hot.resolve(left, right, order).unwrap();
    if let Err(e) = run_case(Kind::Hot, states, order, 1, Some(4), predicted) {
        failures.push(format!("hot loss: {e}"));
    }
    assert!(
        failures.is_empty(),
        "{} loss case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn cross_conflict_counterexamples_and_126_129_split_mapping() {
    let split = [126, 129];
    let protocol = generate(Shape::Cross, split).unwrap();
    let order = [0, 1, 2, 3];
    let cases = [
        ([0, 1, 0, 0], [0, 0], [1, 0], [2u8, 0, 2, 2]),
        ([0, 0, 1, 0], [0, 0], [0, 1], [2u8, 0, 2, 0]),
    ];
    let mut failures = vec![];
    let mut owner_vectors = vec![];
    for (i, (states, want_left, want_right, true_outcomes)) in cases.into_iter().enumerate() {
        let (left_state, right_state) = split_states(split, states);
        assert_eq!((left_state, right_state), (want_left, want_right));
        let left = protocol.left(left_state).unwrap();
        let right = protocol.right(right_state).unwrap();
        let predicted = protocol.resolve(left, right, order).unwrap();
        assert_eq!(predicted, true_outcomes, "case {i} true outcomes");
        let left_owner = participant(Shape::Cross, split, left_state, false, order).unwrap();
        let right_owner = participant(Shape::Cross, split, right_state, true, order).unwrap();
        owner_vectors.push((left_owner, right_owner));
        if let Err(e) = run_case(Kind::Cross, states, order, 1, None, predicted) {
            failures.push(format!("counterexample {i}: {e}"));
        }
    }
    assert_eq!(
        owner_vectors[0].0, owner_vectors[1].0,
        "left owner's independent vectors must collide"
    );
    assert_eq!(
        owner_vectors[0].1, owner_vectors[1].1,
        "right owner's independent vectors must collide"
    );

    let mixed = [1, 2, 1, 2];
    let (mixed_left, mixed_right) = split_states(split, mixed);
    for (pi, &order) in orders().iter().enumerate() {
        let left = protocol.left(mixed_left).unwrap();
        let right = protocol.right(mixed_right).unwrap();
        let predicted = protocol.resolve(left, right, order).unwrap();
        if let Err(e) = run_case(Kind::Cross, mixed, order, pi % 4, None, predicted) {
            failures.push(format!("split 126/129 mixed perm {pi}: {e}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} counterexample/split case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
