use super::*;

fn phase(
    to_s: u128,
    due: u128,
    capacity: u128,
    foreground: [u128; 8],
    charge: [u128; 8],
) -> simulation::Demand {
    simulation::Demand {
        from_s: 0,
        to_s,
        capacity_per_s: [capacity; 8],
        foreground_per_s: foreground,
        repair_charge: charge,
        repair_unit_bytes: 1,
        due_bytes: due,
        audit_pool_per_s: 0,
        search_per_s: 0,
    }
}

fn model(phase: simulation::Demand, recovery_first: bool) -> Model {
    Model {
        phases: vec![phase],
        stored_bytes: 0,
        growing_space_bytes: 0,
        available_bytes: 1,
        memory_bytes: 0,
        memory_limit: 1,
        guard_window_ns: 1,
        ordered_ns_per_s: 1,
        payload_growth_bytes: 0,
        private_slots_bytes: 0,
        cost_pool_bytes: 0,
        cost_link_bytes: 0,
        recovery_first,
        queue_limit_ms: 1_000_000,
    }
}

#[test]
fn nondominated_keeps_cap_ties_and_drops_duplicates_and_losers() {
    let mut points = vec![
        [150, 3, 7],
        [150, 2, 8],
        [155, 2, 8],
        [150, 3, 8],
        [150, 3, 7],
        [160, 1, 9],
        [140, 4, 4],
    ];
    let expected = [[140, 4, 4], [150, 2, 8], [150, 3, 7], [160, 1, 9]];
    assert_eq!(nondominated(&points), expected);
    points.push([140, 4, 4]);
    assert_eq!(nondominated(&points), expected);
}

#[test]
fn coordinate_enumeration_covers_lane_menu_without_repeats() {
    let prices = super::super::tests::menu();
    let got = (0..12)
        .map(|index| allocation(&prices, index))
        .collect::<Vec<_>>();
    assert_eq!(&got[..4], &[(1, 1), (1, 4), (1, 11), (2, 1)]);
    assert_eq!(got[11], (4, 11));
    assert_eq!(
        got.iter().collect::<std::collections::BTreeSet<_>>().len(),
        12
    );
}

fn floor_at_150(pct: u64) -> Result<Option<[u8; 3]>> {
    Ok((pct < 150).then_some([1, 3, 4]))
}

fn always_fails(_pct: u64) -> Result<Option<[u8; 3]>> {
    Ok(Some([0, 2, 6]))
}

fn always_passes(_pct: u64) -> Result<Option<[u8; 3]>> {
    Ok(None)
}

#[test]
fn crossings_reject_altered_pass_and_failure_boundaries() {
    check_crossing(Some(150), Some([1, 3, 4]), 200, floor_at_150).unwrap();
    assert!(check_crossing(Some(150), Some([1, 3, 8]), 200, floor_at_150).is_err());
    assert!(check_crossing(Some(149), Some([1, 3, 4]), 200, floor_at_150).is_err());
    assert!(check_crossing(Some(151), Some([1, 3, 4]), 200, floor_at_150).is_err());
    assert!(check_crossing(None, Some([1, 3, 4]), 200, floor_at_150).is_err());
    check_crossing(None, Some([0, 2, 6]), 200, always_fails).unwrap();
    assert!(check_crossing(None, Some([0, 2, 2]), 200, always_fails).is_err());
    check_crossing(Some(100), None, 200, always_passes).unwrap();
    assert!(check_crossing(Some(100), Some([0, 0, 1]), 200, always_passes).is_err());
}

#[test]
fn outcome_mask_derives_stock_queue_terminal_and_priority_independently() {
    let mut stock = model(phase(1, 0, 1000, [0; 8], [0; 8]), false);
    stock.growing_space_bytes = 2;
    assert_eq!(outcome_mask(&stock).unwrap(), STOCK);
    let mut decision = [0u128; 8];
    decision[0] = 1001;
    let mut lane_zero = model(phase(1, 0, 1000, decision, [0; 8]), false);
    lane_zero.queue_limit_ms = 0;
    assert_eq!(outcome_mask(&lane_zero).unwrap(), 0);
    let mut lane_one = [0u128; 8];
    lane_one[1] = 1001;
    let mut breached = model(phase(1, 0, 1000, lane_one, [0; 8]), false);
    breached.queue_limit_ms = 0;
    assert_eq!(outcome_mask(&breached).unwrap(), 2);
    let mut foreground = [0u128; 8];
    foreground[2] = 1;
    let mut charge = [0u128; 8];
    charge[2] = 2;
    let foreground_first = model(phase(900, 900, 2, foreground, charge), false);
    assert_eq!(outcome_mask(&foreground_first).unwrap(), 2);
    let recovery_first = model(phase(900, 900, 2, foreground, charge), true);
    assert_eq!(outcome_mask(&recovery_first).unwrap(), 0);
    let mut terminal = [0u128; 8];
    terminal[6] = 2;
    let monthly = model(phase(MONTH, 0, 1, terminal, [0; 8]), false);
    assert_eq!(outcome_mask(&monthly).unwrap(), 8);
}
