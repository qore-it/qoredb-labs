use super::fixture::*;
use super::model;
use super::source;
use super::*;
use serde_json::{Value, json};

fn check_bad(value: &Value) {
    assert!(compare(value).is_err());
}

#[test]
fn malformed_receipt_header_rows_cases_and_rates_are_rejected() {
    let good = receipt();
    for path in [
        "/schema",
        "/verified",
        "/qualification",
        "/capacity/frontier_sha256",
        "/capacity/conditional",
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(path).unwrap() = if path == "/verified" || path == "/capacity/conditional"
        {
            json!(false)
        } else {
            json!("wrong")
        };
        check_bad(&bad);
    }
    for path in [
        "/capacity/device_ns",
        "/capacity/limits/watches",
        "/capacity/limits/instances",
        "/capacity/limits/queue",
        "/capacity/limits/files",
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(path).unwrap() = json!(0);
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
    for (field, value) in [
        ("pb", json!(3)),
        ("n", json!(5)),
        ("k", json!(2)),
        ("pack_bytes", json!(0)),
        ("key_bytes", json!(0)),
        ("guarded_pack_bytes", json!(1)),
        ("resident_budget", json!(0)),
        ("low_repairs_per_s", json!(0)),
        ("high_repairs_per_s", json!(0)),
    ] {
        let mut bad = good.clone();
        row_mut(&mut bad, true, 2, 128)[field] = value;
        check_bad(&bad);
    }
    let mut bad = good.clone();
    row_mut(&mut bad, true, 2, 128)["low_repairs_per_s"] = json!(139);
    check_bad(&bad);
    let mut bad = good.clone();
    assert!(
        row_mut(&mut bad, true, 2, 128)["cases"]
            .as_array_mut()
            .unwrap()
            .pop()
            .is_some()
    );
    check_bad(&bad);
    let mut bad = good.clone();
    let cases = row_mut(&mut bad, true, 2, 128)["cases"]
        .as_array_mut()
        .unwrap();
    cases.swap(0, 1);
    check_bad(&bad);
    for (field, value) in [
        ("size", json!(7)),
        ("clock_fit", json!("yes")),
        ("rates", json!({})),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)[field] = value;
        check_bad(&bad);
    }
    for (field, value) in [
        ("q", json!(137)),
        ("q", json!(0)),
        ("conflict_retry_bytes", json!(0)),
        ("modes", json!({})),
        ("modes", json!({"queued": "no"})),
    ] {
        let mut bad = good.clone();
        rate_mut(row_mut(&mut bad, true, 2, 128), 64, "high")[field] = value;
        check_bad(&bad);
    }
}

#[test]
fn malformed_histories_and_queued_fields_are_rejected() {
    let good = receipt();
    for path in [
        "/histories",
        "/histories/0/dense",
        "/histories/0/arms/1/queued",
        "/histories/0/arms/1/windows",
        "/histories/0/arms/1/windows/0/events",
    ] {
        let mut bad = good.clone();
        *bad.pointer_mut(path).unwrap() = match path {
            "/histories" => json!([]),
            "/histories/0/dense" => json!("no"),
            "/histories/0/arms/1/queued" => json!(false),
            "/histories/0/arms/1/windows" => json!([]),
            _ => json!([]),
        };
        check_bad(&bad);
    }
    let mut bad = good.clone();
    bad["histories"][0]["dense"] = json!(true);
    check_bad(&bad);
    let mut bad = good.clone();
    let arms = bad["histories"][0]["arms"].as_array_mut().unwrap();
    let dup = arms[1].clone();
    arms.push(dup);
    check_bad(&bad);
    let mut bad = good.clone();
    bad["histories"][1]["arms"][1]["windows"][0]["events"][0]["selector_ns"] = json!(0);
    check_bad(&bad);
    let mut bad = good.clone();
    bad["histories"][1]["arms"][1]["windows"][0]["events"][0]["cut_ns"] = json!(0);
    check_bad(&bad);
    for (field, value) in [
        ("foreground_ns", json!(7_000_000)),
        ("occupied_ns", json!(1)),
        ("cut_ns", json!(7_100_000)),
        ("foreground_ns", json!(-1)),
        ("selector_ns", json!("x")),
    ] {
        let mut bad = good.clone();
        let e = &mut bad["histories"][1]["arms"][1]["windows"][0]["events"][0];
        if field == "cut_ns" {
            e["selector_ns"] = json!(7_032_980);
        }
        e[field] = value;
        check_bad(&bad);
    }
    for path in ["/modes", "/modes/queued", "/modes/queued/grouped"] {
        let mut bad = good.clone();
        let r = rate_mut(row_mut(&mut bad, true, 2, 128), 64, "high");
        if path == "/modes" {
            r["modes"] = json!({});
        } else if path == "/modes/queued" {
            r["modes"]["queued"] = json!("no");
        } else {
            r["modes"]["queued"]["grouped"] = json!({});
        }
        check_bad(&bad);
    }
    for (field, value) in [
        ("required_lanes", json!(0)),
        ("required_lanes", json!("x")),
        ("resources_fit", json!("yes")),
        ("deadlines_fit", json!(1)),
        ("cut_fit", json!(1)),
        ("selector_fit", json!(1)),
        ("workers_fit", json!(1)),
        ("free_after_bps", json!("x")),
        ("min_members", json!(0)),
        ("headroom_watches", json!(0)),
        ("headroom_instances", json!("x")),
    ] {
        let mut bad = good.clone();
        let q = queued_mut(row_mut(&mut bad, true, 2, 128), 64, "high");
        if field == "min_members" {
            q["grouped"][field] = value;
        } else {
            q[field] = value;
        }
        check_bad(&bad);
    }
    let mut bad = good.clone();
    queued_mut(row_mut(&mut bad, true, 2, 128), 64, "high")
        .as_object_mut()
        .unwrap()
        .remove("free_after_bps");
    check_bad(&bad);
}

#[test]
fn null_lane_and_inherited_infeasibility_give_explicit_no_fit() {
    let changes: [fn(&mut Value); 10] = [
        |q| q["required_lanes"] = Value::Null,
        |q| q["resources_fit"] = json!(false),
        |q| q["deadlines_fit"] = json!(false),
        |q| q["cut_fit"] = json!(false),
        |q| q["selector_fit"] = json!(false),
        |q| q["workers_fit"] = json!(false),
        |q| q["free_after_bps"] = Value::Null,
        |q| q["grouped"]["min_members"] = Value::Null,
        |q| q["headroom_watches"] = Value::Null,
        |q| q["headroom_memory"] = Value::Null,
    ];
    for change in changes {
        let mut prior = receipt();
        let q = queued_mut(row_mut(&mut prior, true, 2, 128), 64, "high");
        change(q);
        let out = compare(&prior).unwrap();
        let row = anchor_out(&out, "high");
        for split in ["split", "pool"] {
            let v = &row[split];
            assert_eq!(v["fit"], false);
            assert_eq!(v["resources_fit"], false);
            assert_eq!(v["headroom_fit"], false);
            assert_eq!(v["joint_device"], false);
            assert_eq!(v["single_preparer_fit"], false);
            assert_eq!(v["headroom_watches"], Value::Null);
            let b = &v["baseline"];
            assert_eq!(b["fit"], false);
            assert_eq!(b["min_useful"], Value::Null);
            assert_eq!(b["max_wait_m_ns"], Value::Null);
            assert_eq!(b["max_wait_full_ns"], Value::Null);
            assert_eq!(b["max_retry_pairs_per_million_due"], Value::Null);
        }
    }
    let mut prior = receipt();
    let q = queued_mut(row_mut(&mut prior, true, 2, 128), 64, "high");
    q["required_lanes"] = Value::Null;
    let out = compare(&prior).unwrap();
    let v = &anchor_out(&out, "high")["split"];
    assert_eq!(v["displaced_claims"], 4);
    assert_eq!(v["slots"], Value::Null);
    assert_eq!(v["scratch_bytes"], Value::Null);
    assert_eq!(v["restart_roles"], Value::Null);
    assert_eq!(
        anchor_out(&out, "high")["pool"]["displaced_claims"],
        Value::Null
    );
}

#[test]
fn d059_credit_and_schedule_flags_are_not_inherited() {
    let mut prior = receipt();
    let q = queued_mut(row_mut(&mut prior, true, 2, 128), 64, "high");
    q["credit_fit"] = json!(false);
    q["schedule_fit"] = json!(false);
    let out = compare(&prior).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["split"]["fit"], true);
    assert_eq!(row["pool"]["fit"], true);
    assert_eq!(row["split"]["baseline"]["min_useful"], 63);
}

#[test]
fn resource_headroom_distinguishes_split_from_pool() {
    let mut watches = receipt();
    watches["capacity"]["limits"]["watches"] = json!(447_600);
    let out = compare(&watches).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["split"]["headroom_limits_fit"], true);
    assert_eq!(row["split"]["fit"], true);
    assert_eq!(row["pool"]["headroom_limits_fit"], false);
    assert_eq!(row["pool"]["headroom_fit"], false);
    assert_eq!(row["pool"]["resources_fit"], false);
    assert_eq!(row["pool"]["fit"], false);
    assert_eq!(row["pool"]["baseline"]["fit"], false);
    assert_eq!(row["pool"]["baseline"]["max_wait_m_ns"], Value::Null);

    let mut memory = receipt();
    row_mut(&mut memory, true, 2, 128)["resident_budget"] = json!(1_536_000_000_000u64);
    let out = compare(&memory).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["split"]["headroom_memory_fit"], true);
    assert_eq!(row["split"]["fit"], true);
    assert_eq!(row["pool"]["headroom_memory_fit"], false);
    assert_eq!(row["pool"]["fit"], false);
}

#[test]
fn horizon_retry_and_exact_traffic_edges() {
    let prior = receipt();
    let out = compare(&prior).unwrap();
    let base = &anchor_out(&out, "high")["split"]["baseline"];
    let p = source::Profile {
        prep_ns: DENSE_PREP as u128,
        selector_ns: DENSE_SELECTOR as u128,
        tail_ns: DENSE_TAIL as u128,
        cut_ns: DENSE_CUT as u128,
        events: 1,
    };
    let input = model::ModelInput {
        profile: &p,
        p: 11,
        slots: 15,
        g: 64,
        q: 138,
        floor: 62,
        free: FREE as u128,
        guarded_pack: GUARDED_PACK as u128,
        retry_bytes: CONFLICT_RETRY as u128,
        split: true,
    };
    let m = 63;
    let wait_m = model::max_wait(&input, m, true).unwrap();
    assert_eq!(wait_m, 2_307_690);
    assert!(model::fits_wait(&input, wait_m, m, true).unwrap());
    assert!(!model::fits_wait(&input, wait_m + 1, m, true).unwrap());
    let wait_g = model::max_wait(&input, 64, true).unwrap();
    assert_eq!(wait_g, 3_719_958);
    assert!(model::fits_wait(&input, wait_g, 64, true).unwrap());
    assert!(!model::fits_wait(&input, wait_g + 1, 64, true).unwrap());
    assert_eq!(base["max_wait_m_ns"], wait_m as u64);
    assert_eq!(base["max_wait_full_ns"], wait_g as u64);

    assert_eq!(
        model::retry_pairs(&input, m, 1_001, 677_864, 10_689_335).unwrap(),
        3_042
    );
    assert_eq!(
        model::retry_pairs(&input, m, 1_001, 662_401, 10_689_335).unwrap(),
        1
    );
    assert_eq!(model::retry_pairs(&input, m, 1_001, 677_864, 0).unwrap(), 0);
    assert!(model::retry_pairs(&input, m, 0, 677_864, 10_689_335).is_err());

    let mut zero = receipt();
    queued_mut(row_mut(&mut zero, true, 2, 128), 64, "high")["free_after_bps"] =
        json!(8_091_795u64);
    let out = compare(&zero).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["split"]["baseline"]["extra_bps"], 8_091_795u64);
    assert_eq!(row["split"]["baseline"]["free_after_extra_bps"], 0);
    assert_eq!(row["split"]["fit"], true);
    assert_eq!(
        row["split"]["baseline"]["max_retry_pairs_per_million_due"],
        0
    );

    let mut under = receipt();
    queued_mut(row_mut(&mut under, true, 2, 128), 64, "high")["free_after_bps"] =
        json!(8_091_794u64);
    let out = compare(&under).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(
        row["split"]["baseline"]["free_after_extra_bps"],
        Value::Null
    );
    assert_eq!(row["split"]["fit"], false);

    let mut full = receipt();
    queued_mut(row_mut(&mut full, true, 2, 128), 64, "high")["grouped"]["min_members"] = json!(64);
    let out = compare(&full).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["split"]["baseline"]["min_useful"], 64);
    assert_eq!(row["split"]["baseline"]["extra_bps"], 0);
    assert_eq!(row["split"]["baseline"]["free_after_extra_bps"], FREE);
    assert_eq!(row["split"]["fit"], true);

    let mut far = receipt();
    far["histories"][1]["arms"][1]["windows"][0]["events"][0]["foreground_ns"] =
        json!(1_100_000_000_000u64);
    let out = compare(&far).unwrap();
    let base = &anchor_out(&out, "high")["split"]["baseline"];
    assert_eq!(base["R_900"], 0);
    assert_eq!(base["H_900"], 0);
    assert_eq!(base["m_900"], Value::Null);
    assert_eq!(base["min_useful"], Value::Null);
    assert_eq!(base["fit"], false);
    assert!(base["R_week"].as_u64().unwrap() > 0);
    assert_eq!(base["max_wait_m_ns"], Value::Null);
}

#[test]
fn overflowing_inputs_and_model_arithmetic_are_rejected_without_panic() {
    let mut overflow = receipt();
    let row = row_mut(&mut overflow, true, 2, 128);
    row["key_bytes"] = json!(u64::MAX);
    queued_mut(row, 64, "high")["required_lanes"] = json!(u64::MAX);
    check_bad(&overflow);

    let mut q_overflow = receipt();
    rate_mut(row_mut(&mut q_overflow, true, 2, 128), 64, "high")["q"] = json!(u64::MAX);
    check_bad(&q_overflow);

    let p = source::Profile::default();
    let input = model::ModelInput {
        profile: &p,
        p: u128::MAX,
        slots: u128::MAX,
        g: u128::MAX,
        q: u128::MAX,
        floor: 1,
        free: u128::MAX,
        guarded_pack: u128::MAX,
        retry_bytes: u128::MAX,
        split: false,
    };
    assert!(model::scenario(&input, 0, 2, true).is_err());
    assert!(model::fits_wait(&input, 0, 1, true).is_err());
    assert!(model::retry_pairs(&input, 1, u128::MAX, u128::MAX, u128::MAX).is_err());
    assert!(
        model::headroom(
            u128::MAX,
            u128::MAX,
            &model::Reserve {
                watches: u128::MAX,
                instances: 1,
                files: u128::MAX,
                memory: u128::MAX
            },
            &source::Limits {
                watches: u128::MAX,
                instances: u128::MAX,
                queue: u128::MAX,
                files: u128::MAX,
            },
            u128::MAX,
        )
        .is_err()
    );
}
