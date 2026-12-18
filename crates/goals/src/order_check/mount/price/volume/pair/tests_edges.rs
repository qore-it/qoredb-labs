use super::fixture::*;
use super::*;
use serde_json::{Value, json};

fn check_bad(value: &Value) {
    assert!(compare(value, &samples()).is_err());
}

#[test]
fn rejected_and_overflowing_inputs_do_not_panic() {
    assert!(compare(&receipt(), &[]).is_err());
    let mut missing = samples();
    missing.retain(|s| !(s.dense && s.shared));
    assert!(compare(&receipt(), &missing).is_err());
    for (total, cut, peak) in [
        (0u64, 1u64, 1u64),
        (1, 0, 1),
        (1, 1, 0),
        (4, 3, 4),
        (4, 5, 5),
    ] {
        assert!(compare(&receipt(), &custom(true, true, total, cut, peak)).is_err());
    }
    assert!(grouped::extra(u128::MAX, u128::MAX, 8192, 1).is_err());
    assert!(grouped::extra(1, 1, 0, 1).is_err());
    assert!(grouped::extra(1, 1, 2, 0).is_err());
    assert!(grouped::extra(1, 1, 2, 3).is_err());
    assert!(deadline::part(u128::MAX, 8192, u64::MAX as u128, WEEKLY_SECONDS).is_err());
    assert!(price::selector_saving(u128::MAX).is_err());
    assert_eq!(price::conflict_extra(u128::MAX, 1).unwrap(), 1u128 << 127);
    assert!(price::conflict_extra(u128::MAX, 2).is_err());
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
        ("low_repairs_per_s", json!(139)),
        ("volumes", json!(0)),
        ("resident_budget", json!(0)),
        ("modes", json!({})),
        (
            "modes",
            json!({"early": {"max_cut_ns": 1, "max_total_ns": 2},
                         "late": {"max_cut_ns": 3, "max_total_ns": 2}}),
        ),
    ] {
        let mut bad = good.clone();
        row_mut(&mut bad, true, 2, 128)[field] = value;
        check_bad(&bad);
    }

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
}

#[test]
fn malformed_rates_and_d057_early_views_are_rejected() {
    let good = receipt();
    for (field, value) in [
        ("q", json!(137)),
        ("live_bps", json!(1)),
        ("added_bps", json!(1)),
        ("traffic_bps", json!(1)),
        ("modes", json!({})),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"][field] = value;
        check_bad(&bad);
    }
    for (field, value) in [
        ("lanes", json!(19)),
        ("headroom_watches", json!(1)),
        ("headroom_instances", json!(1)),
        ("headroom_files", json!(1)),
        ("headroom_queue", json!(15)),
        ("headroom_memory", json!(1)),
        ("headroom_fit", json!(null)),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"]["modes"]["early"][field] =
            value;
        check_bad(&bad);
    }
    for (field, value) in [
        ("headroom_watches", json!(null)),
        ("headroom_instances", json!(null)),
        ("headroom_files", json!(null)),
        ("headroom_queue", json!(null)),
        ("headroom_memory", json!(null)),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["low"]["modes"]["early"][field] =
            value;
        check_bad(&bad);
    }
    let mut bad = good;
    case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"]["modes"]["early"] = json!({});
    check_bad(&bad);
    let mut bad = receipt();
    case_mut(row_mut(&mut bad, true, 2, 128), 64)["rates"]["high"]["modes"] = json!({});
    check_bad(&bad);
}
