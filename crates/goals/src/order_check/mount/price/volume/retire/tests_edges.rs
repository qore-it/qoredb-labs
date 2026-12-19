use super::fixture::*;
use super::*;
use serde_json::{Value, json};

fn check_bad(value: &Value) {
    assert!(compare(value, &samples()).is_err());
}

fn bad_sample(change: impl FnOnce(&mut Sample)) -> Vec<Sample> {
    let mut v = samples();
    change(&mut v[0]);
    v
}

#[test]
fn rejected_and_overflowing_inputs_do_not_panic() {
    let prior = receipt();
    assert!(compare(&prior, &[]).is_err());
    for (d, q) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut missing = samples();
        missing.retain(|s| !(s.dense == d && s.queued == q));
        assert!(compare(&prior, &missing).is_err());
    }
    let changes: [fn(&mut Sample); 12] = [
        |s| s.cut_ns = 0,
        |s| s.selector_ns = 0,
        |s| s.cleanup_ns = 0,
        |s| s.occupied_ns = 0,
        |s| s.foreground_ns = 0,
        |s| s.total_ns = 0,
        |s| s.cut_ns = 3_000_000,
        |s| s.selector_ns = 5_000_000,
        |s| s.foreground_ns = 9_000_000,
        |s| {
            s.selector_ns = 5_000_000;
            s.foreground_ns = 5_000_000;
            s.occupied_ns = 4_000_000;
        },
        |s| s.occupied_ns = 9_000_000,
        |s| s.cleanup_ns = 7_000_000,
    ];
    for change in changes {
        assert!(compare(&prior, &bad_sample(change)).is_err());
    }
    assert!(grouped::extra(u128::MAX, u128::MAX, 8192, 1).is_err());
    assert!(grouped::extra(1, 1, 0, 1).is_err());
    assert!(grouped::extra(1, 1, 2, 0).is_err());
    assert!(grouped::extra(1, 1, 2, 3).is_err());
    assert!(deadline::part(u128::MAX, 8192, u64::MAX as u128, WEEKLY_SECONDS).is_err());
    let huge = deadline::Part {
        pairs_per_lane: u128::MAX,
        lanes: Some(1),
    };
    assert!(deadline::fits(&huge, u128::MAX, u128::MAX, URGENT_SECONDS, 2).is_err());
}

#[test]
fn malformed_receipt_header_rows_and_cases_are_rejected() {
    let good = receipt();
    for (path, value) in [
        ("/schema", json!("wrong")),
        ("/verified", json!(false)),
        ("/qualification", json!("qualified")),
        ("/capacity/frontier_sha256", json!("other")),
        ("/capacity/conditional", json!(false)),
        ("/capacity/device_ns", json!(0)),
        ("/capacity/limits/watches", json!(0)),
        ("/capacity/limits/instances", json!(0)),
        ("/capacity/limits/queue", json!(0)),
        ("/capacity/limits/files", json!(0)),
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(path).unwrap() = value;
        check_bad(&bad);
    }

    let mut bad = good.clone();
    assert!(
        bad["capacity"]["rows"]
            .as_array_mut()
            .unwrap()
            .pop()
            .is_some()
    );
    check_bad(&bad);
    let mut bad = good.clone();
    bad["capacity"]["rows"][0] = bad["capacity"]["rows"][1].clone();
    check_bad(&bad);
    let mut bad = good.clone();
    let cases = row_mut(&mut bad, true, 2, 128)["cases"]
        .as_array_mut()
        .unwrap();
    cases.swap(0, 1);
    check_bad(&bad);
    let mut bad = good.clone();
    let cases = &mut row_mut(&mut bad, true, 2, 128)["cases"];
    assert!(cases.as_array_mut().unwrap().pop().is_some());
    check_bad(&bad);

    for (field, value) in [
        ("pb", json!(3)),
        ("n", json!(5)),
        ("k", json!(2)),
        ("dense", json!("yes")),
        ("key_bytes", json!(KEY_TRUE + 4096)),
        ("guarded_keys_bytes", json!(1)),
        ("guarded_pack_bytes", json!(1)),
        ("low_repairs_per_s", json!(104)),
        ("volumes", json!(0)),
        ("resident_budget", json!(0)),
        ("full_retry_bytes", json!(1)),
        ("modes", json!({})),
        ("modes", json!({"shared": {}, "serial": {}})),
    ] {
        let mut bad = good.clone();
        row_mut(&mut bad, true, 2, 128)[field] = value;
        check_bad(&bad);
    }
    let mut bad = good.clone();
    row_mut(&mut bad, true, 2, 128)["modes"]["shared"]["max_cut_ns"] = json!(0);
    check_bad(&bad);
    let mut bad = good.clone();
    row_mut(&mut bad, true, 2, 128)["modes"]["serial"]["max_peak_cut_ns"] = json!(10_000_000);
    check_bad(&bad);

    for (field, value) in [
        ("size", json!(128)),
        ("d055_resources_fit", json!("yes")),
        ("clock_fit", json!(1)),
        ("free_bps", json!("null")),
        ("rates", json!({})),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)[field] = value;
        check_bad(&bad);
    }
    let mut bad = good;
    case_mut(row_mut(&mut bad, true, 2, 128), 64)["free_bps"] = Value::Null;
    check_bad(&bad);
}

#[test]
fn malformed_rates_and_d058_shared_views_are_rejected() {
    let good = receipt();
    for (field, value) in [
        ("q", json!(137)),
        ("inherited_traffic_bps", json!(1)),
        ("selector_saving_bps", json!(1)),
        ("max_permitted_cut_ns", json!(1)),
        ("max_permitted_peak_cut_ns", json!(1)),
        ("pairs_needed_900", json!(1)),
        ("pairs_needed_week", json!(1)),
        ("conflict_extra_bps", json!(1)),
        ("modes", json!({})),
        ("modes", json!({"shared": {}, "serial": {}})),
        ("modes", json!({"shared": {}})),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"][field] = value;
        check_bad(&bad);
    }
    for (field, value) in [
        ("traffic_bps", json!(1)),
        ("traffic_fit", json!(false)),
        ("free_after_bps", json!(1)),
        ("productive_pair_lanes", json!(1)),
        ("required_lanes", json!(12)),
        ("required_lanes", Value::Null),
        ("cut_fit", json!(false)),
        ("peak_cut_fit", json!(false)),
        ("strict_peak_intersection", json!(false)),
        ("headroom_watches", json!(1)),
        ("headroom_watches", Value::Null),
        ("headroom_watches", json!(447_413)),
        ("headroom_instances", json!(1)),
        ("headroom_files", json!(1)),
        ("headroom_queue", json!(1)),
        ("headroom_memory", json!(1)),
        ("headroom_limits_fit", json!(false)),
        ("headroom_memory_fit", json!(false)),
        ("headroom_fit", json!(false)),
        ("private_staging_bytes", json!(1)),
        ("resources_fit", json!(false)),
        ("schedule_fit", json!(false)),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"]["modes"]["shared"][field] =
            value;
        check_bad(&bad);
    }
    for (field, value) in [
        ("pairs_per_lane_900", json!(1)),
        ("lanes_900", json!(1)),
        ("fit_900", json!(false)),
        ("pairs_per_lane_week", json!(1)),
        ("lanes_week", json!(1)),
        ("fit_week", json!(false)),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"]["modes"]["shared"]["deadline"]
            [field] = value;
        check_bad(&bad);
    }
    let mut bad = good;
    case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"]["modes"] = json!({});
    check_bad(&bad);
}

#[test]
fn no_feasible_state_leaves_lanes_nulls_and_grouped_uncredited() {
    let prior = receipt();
    let out = compare(&prior, &samples()).unwrap();
    let mode = variant(&out, true, 2, 128, 8192, "high", "inline");
    assert_eq!(mode["inherited_fit"], false);
    assert_eq!(mode["required_lanes"], Value::Null);
    assert_eq!(mode["headroom_watches"], Value::Null);
    assert_eq!(mode["private_staging_bytes"], Value::Null);
    assert_eq!(mode["headroom_fit"], false);
    assert_eq!(mode["deadlines_fit"], false);
    assert_eq!(mode["resources_fit"], false);
    assert_eq!(mode["schedule_fit"], false);
    assert_eq!(mode["grouped"]["min_members"], Value::Null);
    assert_eq!(mode["grouped"]["dispersed_fit"], false);
    assert_eq!(mode["max_retries_per_million_useful"], Value::Null);
    assert_eq!(mode["one_in_two_conflict"]["fit"], false);
    assert_eq!(mode["single_preparer_fit"], false);
    assert_eq!(mode["prebooked_fit"], false);
    assert_eq!(mode["joint_device"], false);

    let no_deadline = compare(
        &prior,
        &custom(|s| {
            s.foreground_ns = 12_000_000_000;
            s.total_ns = s.foreground_ns;
        }),
    )
    .unwrap();
    let mode = variant(&no_deadline, true, 2, 128, 64, "high", "inline");
    assert_eq!(mode["cut_fit"], true);
    assert_eq!(mode["selector_fit"], true);
    assert_eq!(mode["min_credits"], 2);
    assert_eq!(mode["productive_pair_lanes"], 1035);
    assert_eq!(mode["required_lanes"], Value::Null);
    assert_eq!(mode["headroom_watches"], Value::Null);
    assert_eq!(mode["private_staging_bytes"], Value::Null);
    assert_eq!(mode["deadlines_fit"], false);
    assert_eq!(mode["resources_fit"], false);
    assert_eq!(mode["schedule_fit"], false);
    assert_eq!(mode["grouped"]["min_members"], Value::Null);
    assert_eq!(mode["grouped"]["dispersed_fit"], false);
    assert_eq!(mode["max_retries_per_million_useful"], Value::Null);
    assert_eq!(mode["prebooked_credits"], 1035);
    assert_eq!(mode["prebooked_fit"], false);
    assert_eq!(mode["single_preparer_fit"], false);
    assert_eq!(mode["joint_device"], false);
}
