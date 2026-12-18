use super::*;
use qoredb_goals::order::sector::Probe;

fn trace(answers: Vec<Option<usize>>, routes: u64) -> access::Trace {
    access::Trace {
        probe: Probe::Exact,
        sha: String::new(),
        answers,
        routes,
    }
}

#[test]
fn exact_probability_bounds_are_directed_and_capped() {
    assert_eq!(probability_bounds(0, 2).unwrap(), (0, 0));
    assert_eq!(
        probability_bounds(1, 2).unwrap(),
        (500_000_000_000, 500_000_000_000)
    );
    assert_eq!(
        probability_bounds(2, 2).unwrap(),
        (750_000_000_000, 750_000_000_000)
    );
    assert_eq!(
        probability_bounds(2, 4).unwrap(),
        (437_500_000_000, 437_500_000_000)
    );
    let (lo, hi) = probability_bounds(1, 3).unwrap();
    assert!(lo <= 333_333_333_333 && hi >= 333_333_333_334);
    assert_eq!((lo, hi), (333_333_333_333, 333_333_333_334));
    assert_eq!(
        probability_bounds(3, 1).unwrap(),
        (1_000_000_000_000, 1_000_000_000_000)
    );
    let capped = probability_bounds(5, 2).unwrap();
    assert_eq!(capped.1, 1_000_000_000_000);
    assert_eq!(capped.0, probability_bounds(4, 2).unwrap().0);
    assert!(capped.0 >= 937_500_000_000);
    assert!(probability_bounds(1, 0).is_err());
    assert!(probability_bounds(1, MAX_GENERATIONS + 1).is_err());
}

#[test]
fn physical_successor_respects_width_and_page_boundaries() {
    assert_eq!(successor(6, 2), 7);
    assert_eq!(successor(7, 2), 16);
    assert_eq!(successor(7, 3), 24);
    assert_eq!(successor(15, 2), 24);
    assert_eq!(successor(15, 3), 32);
}

#[test]
fn skew_and_holes_are_counted_without_null_padding() {
    let t = trace(vec![Some(0), None, Some(0), None, Some(2), Some(0)], 0);
    let v = bounds(&t, 8, 2, 10_000, 0, 4, 6).unwrap();
    assert_eq!(v["hit_count"], 4);
    assert_eq!(v["coordinates"], 2);
    assert_eq!(v["histogram"], json!({"1": 1, "3": 1}));
    assert_eq!(v["one_key_ceiling_bps"], 0);
    assert_eq!(v["selected_ceiling_bps"], v["data_ceiling_bps"]);
    assert_eq!(v["rotating_ceiling_bps"], v["data_ceiling_bps"]);
    let lo = v["distinct_lower_milli"].as_u64().unwrap();
    let hi = v["distinct_upper_milli"].as_u64().unwrap();
    assert!(lo > 0 && lo <= hi && hi <= 2_000);
}

#[test]
fn split_floor_changes_with_k_and_skips_metadata() {
    let t = trace(vec![Some(7)], 0);
    let k2 = bounds(&t, 17, 2, 1_000_000, 0, 4, 1).unwrap();
    let k3 = bounds(&t, 17, 3, 1_000_000, 0, 4, 1).unwrap();
    assert!(k2["split_floor_bps"].as_u64().unwrap() > 0);
    assert_eq!(k3["split_floor_bps"], 0);
    let padding = bounds(&t, 16, 2, 1_000_000, 0, 4, 1).unwrap();
    assert_eq!(padding["split_floor_bps"], 0);
}

#[test]
fn routes_enter_selected_and_rotating_ceilings_but_not_unused() {
    let t = trace(vec![Some(0), Some(1), Some(2), Some(3)], 0);
    let no_route = bounds(&t, 8, 2, 1_000, 4_096, 16, 4).unwrap();
    assert_eq!(no_route["one_key_ceiling_bps"], 0);
    assert_eq!(
        no_route["selected_ceiling_bps"],
        no_route["data_ceiling_bps"]
    );
    assert_eq!(
        no_route["rotating_ceiling_bps"],
        no_route["data_ceiling_bps"]
    );
    let routed_trace = trace(vec![Some(0), Some(1), Some(2), Some(3)], 1);
    let routed = bounds(&routed_trace, 8, 2, 1_000, 4_096, 16, 4).unwrap();
    let data = routed["data_ceiling_bps"].as_u64().unwrap();
    let key = routed["one_key_ceiling_bps"].as_u64().unwrap();
    let selected = routed["selected_ceiling_bps"].as_u64().unwrap();
    let rotating = routed["rotating_ceiling_bps"].as_u64().unwrap();
    let split = routed["split_floor_bps"].as_u64().unwrap();
    assert_eq!(key, 2);
    assert_eq!(selected, data + key);
    assert_eq!(rotating, data + 3 * key);
    let base = data.saturating_sub(split);
    let weighted = (base * 14).div_ceil(16);
    assert_eq!(
        routed["balanced_rotating_ceiling_bps"].as_u64().unwrap(),
        weighted + 3 * key
    );
}

#[test]
fn record_comparisons_count_versions_complete_pages_and_slots() {
    let t = trace(vec![Some(0), Some(1), Some(2), Some(3)], 0);
    let v = bounds(&t, 65, 2, 1_000, 0, 4, 4).unwrap();
    assert_eq!(v["dense_bytes"], 1_000);
    assert_eq!(v["hierarchical_bytes"], 1_000);
    assert_eq!(v["complete_page_ceiling_bps"], 0);
    assert_eq!(v["sparse_slot_bits"], 7);
    let lower = v["sparse_bytes_lower"].as_u64().unwrap();
    let upper = v["sparse_bytes_upper"].as_u64().unwrap();
    assert!(lower <= upper && upper > 0);
}

#[test]
fn partial_pages_cannot_claim_the_last_unchecked_sector() {
    let all = trace((0..8).map(Some).collect(), 0);
    assert_eq!(
        bounds(&all, 8, 3, 1, 0, 5, 8).unwrap()["complete_page_ceiling_bps"],
        1
    );
    let seven = trace((0..7).map(Some).collect(), 0);
    assert_eq!(
        bounds(&seven, 8, 3, 1, 0, 5, 7).unwrap()["complete_page_ceiling_bps"],
        0
    );
}

#[test]
fn malformed_inputs_return_errors_instead_of_panicking() {
    let good = trace(vec![Some(0)], 0);
    assert!(bounds(&good, 4, 2, 10, 0, 4, 1).is_ok());
    assert!(bounds(&good, 4, 2, 0, 0, 4, 1).is_err());
    assert!(bounds(&good, 4, 2, MAX_GENERATIONS as u64 + 1, 0, 4, 1).is_err());
    assert!(bounds(&good, 4, 1, 10, 0, 4, 1).is_err());
    assert!(bounds(&good, 4, 2, 10, 0, 1, 1).is_err());
    assert!(bounds(&good, 4, 2, 10, MAX_ROUTE_BYTES as u64 + 1, 4, 1).is_err());
    assert!(bounds(&good, 0, 2, 10, 0, 4, 1).is_err());
    assert!(bounds(&good, 4, 2, 10, 0, 4, 2).is_err());
    let out_of_range = trace(vec![Some(4)], 0);
    assert!(bounds(&out_of_range, 4, 2, 10, 0, 4, 1).is_err());
    let empty = trace(vec![None, None], 0);
    assert!(bounds(&empty, 4, 2, 10, 0, 4, 2).is_err());
}
