use super::*;
use serde_json::{Value, json};

const PACK: u64 = 3_637_248;
const KEY_TRUE: u64 = 229_376;
const KEY_FALSE: u64 = 163_840;
const LIVE_LOW: u64 = 25_616_640;
const LIVE_HIGH: u64 = 33_667_584;
const RESIDENT: u64 = 2_048_000_000_000;
const FREE: u64 = 113_817_866;
const WATCHES: u64 = 447_060;
const INSTANCES: u64 = 139_707;
const FILES: u64 = 363_237;
const MEMORY: u64 = 1_433_999_018_372;

fn guarded(bytes: u64) -> u64 {
    (u128::from(bytes) * 4160).div_ceil(4096) as u64
}

fn s(dense: bool, early: bool, cut_ns: u64, total_ns: u64) -> Sample {
    Sample {
        dense,
        early,
        cut_ns,
        total_ns,
    }
}

fn cases() -> Vec<Value> {
    GROUP_SIZES
        .iter()
        .map(|&size| {
            json!({
                "size": size,
                "d055_resources_fit": true,
                "free_bps": FREE,
                "clock_fit": false,
                "watches": WATCHES,
                "instances": INSTANCES,
                "files": FILES,
                "memory": MEMORY,
            })
        })
        .collect()
}

fn row(dense: bool, pb: u64, n: u64) -> Value {
    let key = if dense { KEY_TRUE } else { KEY_FALSE };
    json!({
        "dense": dense,
        "pb": pb,
        "n": n,
        "k": 3,
        "volumes": if pb == 2 { 228_894_480 } else { 1_148_444_857 },
        "pack_bytes": PACK,
        "key_bytes": key,
        "guarded_pack_bytes": guarded(PACK),
        "guarded_keys_bytes": guarded(key),
        "resident_budget": RESIDENT,
        "low_repairs_per_s": 105,
        "high_repairs_per_s": 138,
        "charges": {"live_low_bps": LIVE_LOW, "live_high_bps": LIVE_HIGH},
        "cases": cases(),
    })
}

fn receipt() -> Value {
    let mut rows = Vec::new();
    for dense in [false, true] {
        for n in SITE_COUNTS {
            for pb in [2u64, 10] {
                rows.push(row(dense, pb, n));
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-custody/v1",
        "verified": true,
        "qualification": "none",
        "capacity": {
            "conditional": true,
            "device_ns": 646_641,
            "frontier_sha256": plan::PIN,
            "limits": {"watches": 524_288, "instances": 524_288, "queue": 16_384, "files": 524_288},
            "rows": rows,
        },
    })
}

fn samples() -> Vec<Sample> {
    vec![
        s(false, true, 1_000_000, 3_000_000),
        s(false, true, 2_000_000, 4_000_000),
        s(false, false, 5_000_000, 7_000_000),
        s(false, false, 6_000_000, 8_000_000),
        s(true, true, 2_000_000, 4_000_000),
        s(true, true, 3_000_000, 4_000_000),
        s(true, false, 5_000_000, 8_000_000),
        s(true, false, 6_000_000, 8_000_000),
    ]
}

fn custom(dense: bool, early: bool, cut_ns: u64, total_ns: u64) -> Vec<Sample> {
    let mut out = Vec::new();
    for d in [false, true] {
        for e in [false, true] {
            let (cut, total) = if d == dense && e == early {
                (cut_ns, total_ns)
            } else {
                (1, 2)
            };
            out.push(s(d, e, cut, total));
        }
    }
    out
}

fn find_row(out: &Value, dense: bool, pb: u64, n: u64) -> &Value {
    out["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["dense"].as_bool() == Some(dense)
                && r["pb"].as_u64() == Some(pb)
                && r["n"].as_u64() == Some(n)
        })
        .unwrap()
}

fn find_case(out: &Value, dense: bool, pb: u64, n: u64, size: u64) -> &Value {
    find_row(out, dense, pb, n)["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["size"].as_u64() == Some(size))
        .unwrap()
}

fn variant<'a>(
    out: &'a Value,
    dense: bool,
    pb: u64,
    n: u64,
    size: u64,
    rate: &str,
    mode: &str,
) -> &'a Value {
    &find_case(out, dense, pb, n, size)["rates"][rate]["modes"][mode]
}

fn v<'a>(out: &'a Value, rate: &str, mode: &str) -> &'a Value {
    variant(out, true, 2, 128, 64, rate, mode)
}

fn ac(out: &Value) -> &Value {
    find_case(out, true, 2, 128, 64)
}

fn row_mut(receipt: &mut Value, dense: bool, pb: u64, n: u64) -> &mut Value {
    receipt["capacity"]["rows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| {
            r["dense"].as_bool() == Some(dense)
                && r["pb"].as_u64() == Some(pb)
                && r["n"].as_u64() == Some(n)
        })
        .unwrap()
}

fn case_mut(row: &mut Value, size: u64) -> &mut Value {
    row["cases"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|c| c["size"].as_u64() == Some(size))
        .unwrap()
}

fn with_case(change: impl FnOnce(&mut Value)) -> Value {
    let mut receipt = receipt();
    change(case_mut(row_mut(&mut receipt, true, 2, 128), 64));
    compare(&receipt, &samples()).unwrap()
}

#[test]
fn anchor_charges_free_members_and_dispositions() {
    let out = compare(&receipt(), &samples()).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 40);
    assert_eq!(out["frontier_sha256"], plan::PIN);
    assert_eq!(out["conditional"], true);
    assert!(out["assumptions"].as_array().unwrap().len() >= 5);
    let row = find_row(&out, true, 2, 128);
    assert_eq!(row["modes"]["early"]["max_cut_ns"], 3_000_000);
    assert_eq!(row["modes"]["early"]["max_total_ns"], 4_000_000);
    assert_eq!(row["modes"]["late"]["max_cut_ns"], 6_000_000);
    assert_eq!(row["modes"]["late"]["max_total_ns"], 8_000_000);

    let case = find_case(&out, true, 2, 128, 64);
    let high = &case["rates"]["high"];
    assert_eq!(high["added_bps"], 61_082_112u64);
    assert_eq!(high["traffic_bps"], 94_749_696u64);
    assert_eq!(high["free_after_bps"], 19_068_170u64);
    assert_eq!(high["traffic_fit"], true);
    let low = &case["rates"]["low"];
    assert_eq!(low["added_bps"], 46_475_520u64);
    assert_eq!(low["free_after_bps"], 41_725_706u64);

    let early = variant(&out, true, 2, 128, 64, "high", "early");
    assert_eq!(early["lanes"], 1);
    assert_eq!(early["single_lane_fit"], true);
    assert_eq!(early["cut_fit"], true);
    assert_eq!(early["max_permitted_cut_ns"], 5_797_101u64);
    assert_eq!(early["headroom_queue"], 16);
    assert_eq!(early["headroom_memory"], 1_438_293_985_668u64);
    assert_eq!(early["headroom_fit"], true);
    assert_eq!(early["resources_fit"], true);
    assert_eq!(early["exclusion_fit"], true);
    assert_eq!(early["joint_device"], false);
    assert_eq!(early["single_owner_fit"], true);
    let unit = PACK + KEY_TRUE + 8192;
    assert_eq!(early["private_staging_bytes"], unit * 64);
    assert_eq!(early["grouped"]["min_members"], 62);
    assert_eq!(early["grouped"]["extra_bps"], 16_444_615u64);
    assert_eq!(early["grouped"]["free_after_bps"], 2_623_555u64);
    assert_eq!(early["grouped"]["neighbor_members"], 61);
    assert_eq!(early["grouped"]["neighbor_extra_bps"], 25_071_298u64);
    assert_eq!(early["grouped"]["neighbor_fit"], false);
    assert_eq!(early["grouped"]["dispersed_fit"], false);
    assert_eq!(early["deadline"]["first_completion_ns"], 256_000_000u64);
    assert_eq!(early["deadline"]["first_fit_900"], true);
    assert_eq!(early["deadline"]["groups_900"], 2_812u64);
    assert_eq!(early["deadline"]["packs_900"], 179_968u64);
    assert_eq!(early["deadline"]["required_900_packs"], 124_200u64);
    assert_eq!(early["deadline"]["urgent_bound_fit"], true);
    assert_eq!(early["deadline"]["groups_week"], 1_890_000u64);
    assert_eq!(early["deadline"]["packs_week"], 120_960_000u64);
    assert_eq!(early["deadline"]["required_week_packs"], 83_462_400u64);
    assert_eq!(early["deadline"]["weekly_bound_fit"], true);

    let low_early = variant(&out, true, 2, 128, 64, "low", "early");
    assert_eq!(low_early["max_permitted_cut_ns"], 7_619_047u64);
    assert_eq!(low_early["grouped"]["min_members"], 58);
    assert_eq!(low_early["grouped"]["extra_bps"], 40_125_352u64);
    assert_eq!(low_early["grouped"]["neighbor_members"], 57);
    assert_eq!(low_early["grouped"]["neighbor_fit"], false);

    let late = variant(&out, true, 2, 128, 64, "high", "late");
    assert_eq!(late["lanes"], 2);
    assert_eq!(late["single_lane_fit"], false);
    assert_eq!(late["cut_fit"], false);
    assert_eq!(late["headroom_memory"], 1_442_588_952_964u64);
    assert_eq!(late["resources_fit"], true);
    assert_eq!(late["exclusion_fit"], false);
    assert_eq!(late["joint_device"], false);
    assert_eq!(late["single_owner_fit"], false);
    assert_eq!(late["private_staging_bytes"], unit * 64 * 2);
    assert_eq!(late["grouped"]["min_members"], 62);
    assert_eq!(late["deadline"]["first_completion_ns"], 512_000_000u64);
    assert_eq!(late["deadline"]["urgent_bound_fit"], true);
    let low_late = variant(&out, true, 2, 128, 64, "low", "late");
    assert_eq!(low_late["lanes"], 2);
    assert_eq!(low_late["cut_fit"], true);
    assert_eq!(low_late["exclusion_fit"], true);
    assert_eq!(low_late["single_owner_fit"], false);

    let tiny = variant(&out, true, 2, 128, 1, "high", "early");
    assert_eq!(tiny["grouped"]["min_members"], 1);
    assert_eq!(tiny["grouped"]["neighbor_members"], Value::Null);
    assert_eq!(tiny["grouped"]["neighbor_fit"], Value::Null);
    assert_eq!(tiny["grouped"]["dispersed_fit"], true);
}

#[test]
fn clock_joint_and_thresholds() {
    let out = with_case(|c| c["clock_fit"] = json!(true));
    let e = v(&out, "high", "early");
    assert_eq!(e["joint_device"], true);
    assert_eq!(e["single_owner_fit"], true);
    assert_eq!(v(&out, "high", "late")["joint_device"], false);
    assert_eq!(v(&out, "low", "late")["joint_device"], true);
    assert_eq!(v(&out, "low", "late")["single_owner_fit"], false);

    let exact = compare(&receipt(), &custom(true, true, 5_797_101, 5_797_101)).unwrap();
    let e = v(&exact, "high", "early");
    assert_eq!(e["lanes"], 1);
    assert_eq!(e["single_lane_fit"], true);
    assert_eq!(e["cut_fit"], true);
    let over = compare(&receipt(), &custom(true, true, 5_797_102, 5_797_102)).unwrap();
    let e = v(&over, "high", "early");
    assert_eq!(e["lanes"], 2);
    assert_eq!(e["single_lane_fit"], false);
    assert_eq!(e["cut_fit"], false);
    let lane_fit = compare(&receipt(), &custom(true, true, 1, 5_797_101)).unwrap();
    assert_eq!(v(&lane_fit, "high", "early")["lanes"], 1);
    let lane_over = compare(&receipt(), &custom(true, true, 1, 5_797_102)).unwrap();
    assert_eq!(v(&lane_over, "high", "early")["lanes"], 2);

    for (field, inside, outside) in [
        ("watches", 524_272u64, 524_273u64),
        ("instances", 524_286, 524_287),
        ("files", 524_282, 524_283),
    ] {
        let fit = with_case(|c| c[field] = json!(inside));
        assert_eq!(v(&fit, "high", "early")["headroom_limits_fit"], true);
        let short = with_case(|c| c[field] = json!(outside));
        assert_eq!(v(&short, "high", "early")["headroom_limits_fit"], false);
    }
    let fit = with_case(|c| c["memory"] = json!(2_043_705_032_704u64));
    assert_eq!(v(&fit, "high", "early")["headroom_memory_fit"], true);
    let short = with_case(|c| c["memory"] = json!(2_043_705_032_705u64));
    assert_eq!(v(&short, "high", "early")["headroom_memory_fit"], false);

    let mut queues = receipt();
    queues["capacity"]["limits"]["queue"] = json!(16);
    let fit = compare(&queues, &samples()).unwrap();
    assert_eq!(v(&fit, "high", "early")["headroom_limits_fit"], true);
    queues["capacity"]["limits"]["queue"] = json!(15);
    let short = compare(&queues, &samples()).unwrap();
    assert_eq!(v(&short, "high", "early")["headroom_limits_fit"], false);

    let scaled = with_case(|c| c["watches"] = json!(524_257));
    assert_eq!(v(&scaled, "high", "early")["headroom_limits_fit"], true);
    assert_eq!(v(&scaled, "high", "late")["headroom_limits_fit"], false);
}

#[test]
fn traffic_free_d055_deadline_and_overflow_boundaries() {
    let exact = with_case(|c| c["free_bps"] = json!(94_749_696u64));
    let high = &ac(&exact)["rates"]["high"];
    assert_eq!(high["traffic_fit"], true);
    assert_eq!(high["free_after_bps"], 0u64);
    assert_eq!(v(&exact, "high", "early")["resources_fit"], true);
    let short = with_case(|c| c["free_bps"] = json!(94_749_695u64));
    let high = &ac(&short)["rates"]["high"];
    assert_eq!(high["traffic_fit"], false);
    assert_eq!(high["free_after_bps"], Value::Null);
    let early = v(&short, "high", "early");
    assert_eq!(early["resources_fit"], false);
    assert_eq!(early["grouped"]["min_members"], Value::Null);
    assert_eq!(early["grouped"]["dispersed_fit"], false);
    let none = with_case(|c| c["free_bps"] = Value::Null);
    let high = &ac(&none)["rates"]["high"];
    assert_eq!(high["traffic_fit"], false);
    assert_eq!(high["free_after_bps"], Value::Null);
    assert_eq!(v(&none, "high", "early")["resources_fit"], false);
    let zero = with_case(|c| c["free_bps"] = json!(0));
    assert_eq!(v(&zero, "high", "early")["headroom_fit"], true);
    assert_eq!(v(&zero, "high", "early")["resources_fit"], false);
    let no_d055 = with_case(|c| c["d055_resources_fit"] = json!(false));
    let high = &ac(&no_d055)["rates"]["high"];
    assert_eq!(high["traffic_fit"], true);
    assert_eq!(high["free_after_bps"], 19_068_170u64);
    let early = v(&no_d055, "high", "early");
    assert_eq!(early["headroom_fit"], true);
    assert_eq!(early["resources_fit"], false);
    assert_eq!(early["grouped"]["min_members"], Value::Null);
    assert_eq!(early["grouped"]["dispersed_fit"], false);
    let slow = compare(&receipt(), &custom(true, true, 1, 1_000_000_000_000)).unwrap();
    let slow_early = v(&slow, "high", "early");
    assert_eq!(slow_early["lanes"], 172_500u64);
    let deadline = &slow_early["deadline"];
    assert_eq!(deadline["first_fit_900"], false);
    assert_eq!(deadline["groups_900"], 0);
    assert_eq!(deadline["packs_900"], 0);
    assert_eq!(deadline["urgent_bound_fit"], false);
    assert_eq!(deadline["packs_week"], 77_280_000u64);
    assert_eq!(deadline["required_week_packs"], 83_462_400u64);
    assert_eq!(deadline["weekly_bound_fit"], false);

    let mut bad = receipt();
    case_mut(row_mut(&mut bad, true, 2, 128), 64)["memory"] = json!(u64::MAX);
    assert!(compare(&bad, &samples()).is_err());
    let mut huge = receipt();
    let r = row_mut(&mut huge, true, 2, 128);
    r["low_repairs_per_s"] = json!(u64::MAX);
    r["high_repairs_per_s"] = json!(u64::MAX);
    assert!(compare(&huge, &custom(true, true, 1, u64::MAX)).is_err());
    assert!(compare(&receipt(), &custom(true, true, u64::MAX, u64::MAX)).is_err());
}

#[test]
fn order_and_samples_are_preserved_and_validated() {
    let out = compare(&receipt(), &samples()).unwrap();
    let mut reversed = samples();
    reversed.reverse();
    let other = compare(&receipt(), &reversed).unwrap();
    assert_eq!(out["rows"], other["rows"]);

    let mut swapped = receipt();
    let rows = swapped["capacity"]["rows"].as_array_mut().unwrap();
    let first = rows[0].clone();
    let second = rows[1].clone();
    rows.swap(0, 1);
    let ordered = compare(&swapped, &samples()).unwrap();
    assert_eq!(ordered["rows"][0]["n"], second["n"]);
    assert_eq!(ordered["rows"][0]["pb"], second["pb"]);
    assert_eq!(ordered["rows"][1]["n"], first["n"]);
    assert_eq!(ordered["rows"][1]["pb"], first["pb"]);

    assert!(compare(&receipt(), &[]).is_err());
    let mut missing = samples();
    missing.retain(|s| !(s.dense && s.early));
    assert!(compare(&receipt(), &missing).is_err());
    let mut zero_cut = samples();
    zero_cut[0].cut_ns = 0;
    assert!(compare(&receipt(), &zero_cut).is_err());
    let mut zero_total = samples();
    zero_total[0].total_ns = 0;
    assert!(compare(&receipt(), &zero_total).is_err());
    let mut reversed_window = samples();
    reversed_window[0].cut_ns = 5;
    reversed_window[0].total_ns = 4;
    assert!(compare(&receipt(), &reversed_window).is_err());
}

#[test]
fn malformed_receipt_rows_cases_and_limits_are_rejected() {
    let good = receipt();
    let check = |value: &Value| assert!(compare(value, &samples()).is_err());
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
        check(&bad);
    }

    let mut bad = good.clone();
    assert!(
        bad["capacity"]["rows"]
            .as_array_mut()
            .unwrap()
            .pop()
            .is_some()
    );
    check(&bad);
    let mut bad = good.clone();
    bad["capacity"]["rows"][0] = bad["capacity"]["rows"][1].clone();
    check(&bad);
    let mut bad = good.clone();
    let cases_swapped = row_mut(&mut bad, true, 2, 128)["cases"]
        .as_array_mut()
        .unwrap();
    cases_swapped.swap(0, 1);
    check(&bad);
    let mut bad = good.clone();
    let cases = &mut row_mut(&mut bad, true, 2, 128)["cases"];
    assert!(cases.as_array_mut().unwrap().pop().is_some());
    check(&bad);

    for (field, value) in [
        ("pb", json!(3)),
        ("n", json!(5)),
        ("k", json!(2)),
        ("dense", json!("yes")),
        ("key_bytes", json!(KEY_TRUE + 4096)),
        ("guarded_keys_bytes", json!(1)),
        ("low_repairs_per_s", json!(139)),
        ("high_repairs_per_s", json!(137)),
        ("charges", json!({})),
        ("volumes", json!(0)),
    ] {
        let mut bad = good.clone();
        assert_ne!(row_mut(&mut bad, true, 2, 128)[field], value);
        row_mut(&mut bad, true, 2, 128)[field] = value;
        check(&bad);
    }

    for (field, value) in [
        ("size", json!(128)),
        ("d055_resources_fit", json!("yes")),
        ("clock_fit", json!(1)),
        ("free_bps", json!("null")),
        ("watches", json!(0)),
        ("instances", json!(0)),
        ("files", json!(0)),
        ("memory", json!(0)),
    ] {
        let mut bad = good.clone();
        case_mut(row_mut(&mut bad, true, 2, 128), 64)[field] = value;
        check(&bad);
    }
}
