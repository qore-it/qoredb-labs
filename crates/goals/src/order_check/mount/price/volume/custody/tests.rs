use super::*;
use serde_json::{Value, json};

const SITES: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];
const PUSH: u64 = 2_506_752;
const BUDGET: u64 = 2_048_000_000_000;
const PACK: u64 = 3_637_248;

fn cases(volumes: u64, n: u64, wide: u64, extra: Option<u64>) -> Vec<Value> {
    let mut out = Vec::new();
    for &size in &SIZES {
        let groups = volumes.div_ceil(size);
        let watches = (16 * groups).div_ceil(n);
        let instances = (5 * groups).div_ceil(n);
        let files = (13 * groups).div_ceil(n) + 1;
        let queue = watches.div_ceil(instances);
        let renew = (size * 18_711_680).div_ceil(900);
        let memory = wide + 32 * volumes + 1024 * watches * n + 4096 * instances * n;
        let traffic = extra.is_some_and(|room| PUSH + renew <= room);
        let memory_fit = memory <= BUDGET;
        let limits =
            watches <= 524_288 && instances <= 524_288 && queue <= 16_384 && files <= 524_288;
        out.push(json!({
            "size": size,
            "watches": watches,
            "instances": instances,
            "files": files,
            "memory": memory,
            "renew_bps": renew,
            "resources_fit": traffic && memory_fit && limits,
            "traffic_fit": traffic,
            "memory_fit": memory_fit,
            "limits_fit": limits,
        }));
    }
    out
}

fn volumes(pb: u64) -> u64 {
    if pb == 2 { 228_894_480 } else { 1_148_444_857 }
}

fn wide(dense: bool, pb: u64) -> u64 {
    match (dense, pb) {
        (false, 2) => 703_367_306_756,
        (false, _) => 3_529_043_443_300,
        (true, 2) => 1_294_830_643_076,
        (true, _) => 6_496_624_953_788,
    }
}

fn fence_receipt(extra: Option<u64>) -> Value {
    let mut rows = Vec::new();
    for dense in [false, true] {
        for n in SITES {
            for pb in [2u64, 10] {
                let v = volumes(pb);
                let w = wide(dense, pb);
                rows.push(json!({
                    "dense": dense,
                    "pb": pb,
                    "n": n,
                    "volumes": v,
                    "extra_bps": extra,
                    "push_bps": PUSH,
                    "wide_map_bytes": w,
                    "cases": cases(v, n, w, extra),
                }));
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-fence/v1",
        "verified": true,
        "qualification": "none",
        "columns_sha256": "column-receipt-pin",
        "report_sha256": "fence-pin",
        "limits": {
            "watches": 524_288,
            "instances": 524_288,
            "queue": 16_384,
            "files": 524_288,
        },
        "capacity": {
            "device_ns": 646_641,
            "frontier_sha256": plan::PIN,
            "rows": rows,
        },
    })
}

fn columns_receipt() -> Value {
    let mut rows = Vec::new();
    for dense in [false, true] {
        for n in SITES {
            for pb in [2u64, 10] {
                let v = volumes(pb);
                let cold = if dense { 254_142_438 } else { 251_882_550 };
                rows.push(json!({
                    "dense": dense,
                    "pb": pb,
                    "n": n,
                    "k": 3,
                    "volumes": v,
                    "restore_bps": 500_000_001u64,
                    "restore_io_bps": 967_970_591u64,
                    "cold_archive_bps": cold,
                    "budget_ns": 75_520,
                    "resident_budget": BUDGET,
                }));
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-columns/v1",
        "verified": true,
        "qualification": "none",
        "report_sha256": "column-receipt-pin",
        "histories": [
            {"dense": false, "keys": 163_840, "pack": PACK},
            {"dense": true, "keys": 229_376, "pack": PACK},
        ],
        "capacity": {
            "device_ns": 646_641,
            "frontier_sha256": plan::PIN,
            "rows": rows,
        },
    })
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

fn with_fence_case(change: impl FnOnce(&mut Value)) -> Value {
    let mut fence = fence_receipt(Some(117_655_227));
    let row = row_mut(&mut fence, true, 2, 128);
    change(case_mut(row, 64));
    compare(&fence, &columns_receipt()).unwrap()
}

fn with_column_row(change: impl FnOnce(&mut Value)) -> Value {
    let mut columns = columns_receipt();
    change(row_mut(&mut columns, true, 2, 128));
    compare(&fence_receipt(Some(117_655_227)), &columns).unwrap()
}

#[test]
fn scattered_anchor_rates_charges_and_free_are_exact() {
    let out = compare(&fence_receipt(Some(117_655_227)), &columns_receipt()).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 40);
    assert_eq!(out["pack_bytes"], PACK);
    assert_eq!(out["conditional"], true);
    assert_eq!(out["grouped_reread_modelled"], true);
    assert_eq!(out["grouped_reread_implemented"], false);
    assert!(out["assumptions"].as_array().unwrap().len() >= 5);
    let row = find_row(&out, true, 2, 128);
    assert_eq!(row["low_repairs_per_s"], 105);
    assert_eq!(row["high_repairs_per_s"], 138);
    assert_eq!(row["key_bytes"], 229_376);
    assert_eq!(row["guarded_pack_bytes"], 3_694_080);
    assert_eq!(row["guarded_keys_bytes"], 232_960);
    assert_eq!(row["live_extra_bytes"], 243_968);
    assert_eq!(row["clock_fit"], false);
    let c = find_case(&out, true, 2, 128, 64);
    assert_eq!(c["free_bps"], 113_817_866);
    assert_eq!(c["temporary_memory_bytes"], 4_294_967_296u64);
    assert_eq!(c["memory_with_headroom"], 1_438_293_985_668u64);
    assert_eq!(c["watches_with_headroom"], 447_076);
    assert_eq!(c["instances_with_headroom"], 139_709);
    assert_eq!(c["files_with_headroom"], 363_243);
    assert_eq!(c["queue_with_headroom"], 8);
    assert_eq!(c["headroom_fit"], true);
    assert_eq!(c["resources_fit"], true);
    assert_eq!(c["clock_fit"], false);
    assert_eq!(c["joint_device"], false);
    let charges = &row["charges"];
    assert_eq!(charges["live_low_bps"], 25_616_640);
    assert_eq!(charges["live_high_bps"], 33_667_584);
    assert_eq!(charges["full_low_keys_bps"], 24_460_800);
    assert_eq!(charges["full_low_pack_bps"], 375_661_758);
    assert_eq!(charges["full_high_pack_bps"], 493_726_882);
    assert_eq!(charges["full_low_bps"], 425_739_198);
    assert_eq!(charges["full_high_bps"], 559_542_946);
    assert_eq!(charges["switch_low_bps"], 105_679_673);
    assert_eq!(charges["switch_high_bps"], 138_893_284);
    assert_eq!(c["switch_low_fit"], true);
    assert_eq!(c["switch_high_fit"], false);
    assert_eq!(c["full_low_fit"], false);
    assert_eq!(c["live_low_fit"], true);
    let small = find_case(&out, true, 2, 128, 1);
    assert_eq!(small["grouped_extra_low_bps"], 0);
    assert_eq!(find_case(&out, true, 2, 128, 8192)["free_bps"], Value::Null);
}

#[test]
fn private_copy_reopen_failed_handoffs_and_group_amplification() {
    let out = compare(&fence_receipt(Some(117_655_227)), &columns_receipt()).unwrap();
    let c = find_case(&out, true, 2, 128, 64);
    let charges = &find_row(&out, true, 2, 128)["charges"];
    assert_eq!(charges["live_private_low_bps"], 25_616_640 + 775_756_800);
    assert_eq!(charges["live_private_high_bps"], 33_667_584 + 1_019_566_080);
    assert_eq!(charges["live_reopen_low_bps"], 25_616_640 + 387_878_400);
    assert_eq!(charges["live_reopen_high_bps"], 33_667_584 + 509_783_040);
    assert_eq!(c["live_private_low_fit"], false);
    assert_eq!(c["live_reopen_low_fit"], false);
    assert_eq!(c["failed_handoff_bytes"], 18_503_424);
    assert_eq!(c["live_margin_low_bps"], 88_201_226);
    assert_eq!(c["live_margin_high_bps"], 80_150_282);
    assert_eq!(c["failed_handoffs_per_million_s_low"], 4_766_751);
    assert_eq!(c["failed_handoffs_per_million_s_high"], 4_331_645);
    assert_eq!(c["grouped_extra_low_bps"], 24_436_339_200u64);
    assert_eq!(c["grouped_extra_high_bps"], 32_116_331_520u64);
    assert_eq!(c["grouped_live_low_fit"], false);
    let no_fit = find_case(&out, true, 2, 128, 8192);
    assert_eq!(no_fit["resources_fit"], false);
    assert!(no_fit["failed_handoffs_per_million_s_low"].is_null());
    assert!(no_fit["live_margin_low_bps"].is_null());
}

#[test]
fn free_nulls_and_headroom_boundaries_are_adjacent() {
    let none = compare(&fence_receipt(None), &columns_receipt()).unwrap();
    for row in none["rows"].as_array().unwrap() {
        for c in row["cases"].as_array().unwrap() {
            assert!(c["free_bps"].is_null());
            assert_eq!(c["resources_fit"], false);
            assert_eq!(c["joint_device"], false);
            assert!(c["failed_handoffs_per_million_s_low"].is_null());
            assert!(c["live_margin_high_bps"].is_null());
        }
    }
    let under = compare(&fence_receipt(Some(1)), &columns_receipt()).unwrap();
    let c = find_case(&under, true, 2, 128, 64);
    assert!(c["free_bps"].is_null());
    assert_eq!(c["resources_fit"], false);
    assert!(c["failed_handoffs_per_million_s_low"].is_null());
    let zero = compare(&fence_receipt(Some(PUSH + 1_330_609)), &columns_receipt()).unwrap();
    let c = find_case(&zero, true, 2, 128, 64);
    assert_eq!(c["free_bps"], 0);
    assert_eq!(c["resources_fit"], true);
    assert_eq!(c["live_low_fit"], false);
    assert!(c["failed_handoffs_per_million_s_low"].is_null());

    let fit = |out: &Value| find_case(out, true, 2, 128, 64)["resources_fit"].clone();
    let out = with_fence_case(|c| c["watches"] = json!(524_272));
    assert_eq!(fit(&out), true);
    let out = with_fence_case(|c| c["watches"] = json!(524_273));
    assert_eq!(fit(&out), false);
    let out = with_fence_case(|c| c["instances"] = json!(524_286));
    assert_eq!(fit(&out), true);
    let out = with_fence_case(|c| c["instances"] = json!(524_287));
    assert_eq!(fit(&out), false);
    let out = with_fence_case(|c| c["files"] = json!(524_282));
    assert_eq!(fit(&out), true);
    let out = with_fence_case(|c| c["files"] = json!(524_283));
    assert_eq!(fit(&out), false);
    let out = with_fence_case(|c| c["memory"] = json!(2_043_705_032_704u64));
    assert_eq!(fit(&out), true);
    let out = with_fence_case(|c| c["memory"] = json!(2_043_705_032_705u64));
    assert_eq!(fit(&out), false);

    let mut fence = fence_receipt(Some(117_655_227));
    fence["limits"]["queue"] = json!(8);
    let out = compare(&fence, &columns_receipt()).unwrap();
    assert_eq!(fit(&out), true);
    fence["limits"]["queue"] = json!(7);
    let out = compare(&fence, &columns_receipt()).unwrap();
    assert_eq!(fit(&out), false);

    let out = with_fence_case(|c| c["resources_fit"] = json!(false));
    let c = find_case(&out, true, 2, 128, 64);
    assert_eq!(c["d055_resources_fit"], false);
    assert_eq!(c["headroom_fit"], true);
    assert_eq!(c["resources_fit"], false);
    assert_eq!(c["free_bps"], 113_817_866);
    assert!(c["live_margin_low_bps"].is_null());
    let out = with_column_row(|r| r["budget_ns"] = json!(646_640));
    let c = find_case(&out, true, 2, 128, 64);
    assert_eq!(c["resources_fit"], true);
    assert_eq!(c["clock_fit"], false);
    assert_eq!(c["joint_device"], false);
    let out = with_column_row(|r| r["budget_ns"] = json!(646_641));
    let c = find_case(&out, true, 2, 128, 64);
    assert_eq!(c["resources_fit"], true);
    assert_eq!(c["clock_fit"], true);
    assert_eq!(c["joint_device"], true);
}

#[test]
fn bad_pins_rows_histories_and_overflow_are_rejected() {
    let fence = fence_receipt(Some(117_655_227));
    let columns = columns_receipt();
    let check = |f: &Value, c: &Value| assert!(compare(f, c).is_err());

    let mut bad = fence.clone();
    bad["schema"] = json!("wrong");
    check(&bad, &columns);
    let mut bad = fence.clone();
    bad["verified"] = json!(false);
    check(&bad, &columns);
    let mut bad = fence.clone();
    bad["qualification"] = json!("qualified");
    check(&bad, &columns);
    let mut bad = columns.clone();
    bad["schema"] = json!("wrong");
    check(&fence, &bad);
    let mut bad = columns.clone();
    bad["verified"] = json!(false);
    check(&fence, &bad);
    let mut bad = columns.clone();
    bad["report_sha256"] = json!("other");
    check(&fence, &bad);
    let mut bad = fence.clone();
    bad["columns_sha256"] = json!("other");
    check(&bad, &columns);
    let mut bad = columns.clone();
    bad["capacity"]["frontier_sha256"] = json!("other");
    check(&fence, &bad);
    let mut bad = columns.clone();
    bad["capacity"]["device_ns"] = json!(646_640);
    check(&fence, &bad);
    let mut bad = columns.clone();
    bad["histories"][0]["pack"] = json!(PACK + 1);
    check(&fence, &bad);
    let mut bad = columns.clone();
    bad["histories"][1]["dense"] = json!(false);
    check(&fence, &bad);
    let mut bad = columns.clone();
    bad["histories"][0]["keys"] = json!(0);
    check(&fence, &bad);
    let mut bad = fence.clone();
    bad["limits"]["queue"] = json!(0);
    check(&bad, &columns);
    let mut bad = fence.clone();
    assert!(
        bad["capacity"]["rows"]
            .as_array_mut()
            .unwrap()
            .pop()
            .is_some()
    );
    check(&bad, &columns);
    let mut bad = fence.clone();
    bad["capacity"]["rows"][0] = bad["capacity"]["rows"][1].clone();
    check(&bad, &columns);
    let mut bad = columns.clone();
    let first = bad["capacity"]["rows"][0].clone();
    bad["capacity"]["rows"][0] = bad["capacity"]["rows"][1].clone();
    bad["capacity"]["rows"][1] = first;
    check(&fence, &bad);
    let mut bad = fence.clone();
    row_mut(&mut bad, false, 2, 6)["volumes"] = json!(1);
    check(&bad, &columns);
    let mut bad = columns.clone();
    row_mut(&mut bad, false, 2, 6)["k"] = json!(2);
    check(&fence, &bad);
    let mut bad = fence.clone();
    row_mut(&mut bad, false, 2, 6)["n"] = json!(5);
    check(&bad, &columns);
    let mut bad = fence.clone();
    row_mut(&mut bad, false, 2, 6)["extra_bps"] = json!("null");
    check(&bad, &columns);
    let mut bad = fence.clone();
    row_mut(&mut bad, false, 2, 6)["push_bps"] = json!(0);
    check(&bad, &columns);
    let mut bad = fence.clone();
    row_mut(&mut bad, false, 2, 6)["wide_map_bytes"] = json!(u64::MAX);
    check(&bad, &columns);
    let mut bad = fence.clone();
    case_mut(row_mut(&mut bad, false, 2, 6), 64)["resources_fit"] = json!("yes");
    check(&bad, &columns);
    let mut bad = fence.clone();
    case_mut(row_mut(&mut bad, false, 2, 6), 64)["size"] = json!(128);
    check(&bad, &columns);
    let mut bad = fence.clone();
    case_mut(row_mut(&mut bad, false, 2, 6), 64)["memory"] = json!(1);
    check(&bad, &columns);
    let mut bad = columns.clone();
    row_mut(&mut bad, true, 2, 128)["restore_bps"] = json!(0);
    check(&fence, &bad);
    let mut bad = columns.clone();
    row_mut(&mut bad, true, 2, 128)["restore_io_bps"] = json!(500_000_000);
    check(&fence, &bad);
    let mut bad = fence.clone();
    case_mut(row_mut(&mut bad, true, 2, 128), 64)["memory"] = json!(u64::MAX);
    check(&bad, &columns);
    let mut bad = columns.clone();
    bad["histories"][0]["pack"] = json!(u64::MAX);
    bad["histories"][1]["pack"] = json!(u64::MAX);
    bad["histories"][0]["keys"] = json!(u64::MAX);
    bad["histories"][1]["keys"] = json!(u64::MAX);
    check(&fence, &bad);
    let mut bad = columns.clone();
    row_mut(&mut bad, true, 2, 128)["restore_io_bps"] = json!(u64::MAX);
    row_mut(&mut bad, true, 2, 128)["cold_archive_bps"] = json!(1);
    check(&fence, &bad);
}
