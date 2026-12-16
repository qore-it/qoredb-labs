use super::*;

const WEIGHTS: [u64; 19] = [
    8563, 2538, 2030, 1524, 1023, 1523, 2538, 1021, 16643, 2026, 2539, 1525, 2031, 4558, 1527,
    2030, 8562, 1016, 2537,
];

fn route(sizes: &[u64], limit: usize) -> (Vec<u8>, u64) {
    let mut state = Placement::empty(CodePlacement::Window);
    let mut masks = Vec::new();
    for i in 0..sizes.len() {
        let (m, changes) = choose(state.loads, &sizes[i..(i + limit).min(sizes.len())]).unwrap();
        assert!(m < 16 && changes <= STEPS);
        if limit == 1 {
            assert_eq!(changes, 0);
        }
        state.loads[m as usize] += sizes[i];
        masks.push(m);
    }
    (masks, state.distribution().1)
}

#[test]
fn the_ninth_piece_changes_the_first_decision_but_the_tenth_cannot() {
    let (masks, peak) = route(&WEIGHTS, WIDTH);
    assert_eq!(
        masks,
        [
            7, 11, 11, 11, 13, 14, 14, 12, 0, 3, 10, 3, 6, 14, 11, 5, 13, 4, 9
        ]
    );
    assert_eq!(peak, 20194);
    assert_eq!(route(&WEIGHTS, 1).1, 23243);
    assert_eq!(route(&WEIGHTS, 8).1, 21219);
    for n in 1..=WIDTH {
        let prefix = route(&WEIGHTS[..n], WIDTH);
        assert_eq!(prefix.0[0], route(&WEIGHTS, n).0[0]);
    }
    let mut shifted = WEIGHTS;
    shifted[WIDTH..].fill(55);
    assert_eq!(route(&shifted, WIDTH).0[0], masks[0]);
}

#[test]
fn every_mask_has_exactly_six_consistent_cross_group_charges() {
    for m in 0..16u8 {
        let costs = Links::default().add(m, 765);
        assert_eq!(costs.0.iter().sum::<u64>(), 4590);
        for (i, (a, b)) in PAIRS.into_iter().enumerate() {
            let source = CodePlacement::Window.slot(m, a);
            let dest = CodePlacement::Online.slot(m, b);
            assert_eq!(source / 2, a);
            assert_eq!(dest / 2, b);
            assert_eq!(costs.0[4 * i + 2 * (source % 2) + dest % 2], 765);
        }
        assert_eq!(costs.remove(m, 765).0, [0; 24]);
    }
}

#[test]
fn the_solver_rejects_empty_oversized_or_unrepresentable_windows() {
    for weights in [&[][..], &[1, 0], &[1; 10]] {
        assert!(choose([0; 16], weights).is_err());
    }
    assert!(choose([u64::MAX; 16], &[1]).is_err());
    assert!(choose([0; 16], &[u64::MAX, 1]).is_err());
    assert!(choose([0; 16], &[u64::MAX - 1, 1]).is_ok());
}
