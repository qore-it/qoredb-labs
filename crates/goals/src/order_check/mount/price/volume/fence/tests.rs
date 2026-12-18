use super::*;
use serde_json::{Value, json};

const SITE_COUNTS: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];

fn row(dense: bool, pb: u64, n: u64, extra: Option<u64>) -> Value {
    let volumes = 228_894_480u64;
    let requests = 811_344u64;
    json!({
        "dense": dense,
        "pb": pb,
        "n": n,
        "volumes": volumes,
        "resident_budget": 2_048_000_000_000u64,
        "reload_guarded_bytes": 18_711_680u64,
        "restore_bps": 500_000_001u64,
        "budget_ns": 75_520u64,
        "paths": [{
            "adaptive": true,
            "wide_map_bytes": 1_294_830_643_076u64,
            "passes": [{
                "mode": "Effective",
                "width": 512,
                "requests_s": requests,
                "pool": 7_882_344_773u64,
                "extra_bps": extra,
                "live_checks_s_if_linear": requests * 12 * volumes,
            }]
        }]
    })
}

fn receipt_rows(rows: Vec<Value>) -> Value {
    json!({
        "schema": "qoredb-goals/verify-columns/v1",
        "verified": true,
        "capacity": {
            "device_ns": 646_641u64,
            "frontier_sha256": "cacdbb80c7f175fe5985047b741766d0edf7951eb7d8dc7407e072f33b5d81f7",
            "rows": rows,
        }
    })
}

fn receipt(extra: Option<u64>) -> Value {
    let mut rows = Vec::new();
    for dense in [false, true] {
        for pb in [2u64, 10] {
            for n in SITE_COUNTS {
                rows.push(row(dense, pb, n, extra));
            }
        }
    }
    receipt_rows(rows)
}

fn generous() -> Limits {
    Limits {
        watches: u64::MAX,
        instances: u64::MAX,
        queue: u64::MAX,
        files: u64::MAX,
    }
}

fn host() -> Limits {
    Limits {
        watches: 524_288,
        instances: 524_288,
        queue: 16_384,
        files: 524_288,
    }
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

#[test]
fn change_rate_terms_use_integer_ceilings_and_checked_overflow() {
    let ch = changes(228_894_480, 500_000_001).unwrap();
    assert_eq!((ch.growth, ch.total), (12, 153));
    assert_eq!(changes(0, PACK_BYTES).unwrap().total, 13);
    assert_eq!(changes(0, PACK_BYTES + 1).unwrap().total, 14);
    assert_eq!(changes(78_545_454, 0).unwrap().total, 13);
    assert_eq!(changes(78_545_455, 0).unwrap().total, 14);
    assert_eq!(ceil_div(0, 7).unwrap(), 0);
    assert_eq!(ceil_div(1, 7).unwrap(), 1);
    assert!(ceil_div(1, 0).is_err());
    assert!(mul(u128::MAX, 2).is_err());
    assert!(add(u128::MAX, 1).is_err());
    assert!(case_memory(u128::MAX, 1, 0, 0, 1).is_err());
}

#[test]
fn grouped_cases_and_memory_are_exact_ceilings() {
    let out = compare(&receipt(Some(117_655_227)), &host()).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 40);
    let row = find_row(&out, true, 2, 128);
    assert_eq!(row["extra_bps"].as_u64(), Some(117_655_227u64));
    assert_eq!(row["live_checks_s"], 2_228_545_955_773_440u64);
    assert_eq!(row["changes_s"], 153u64);
    assert_eq!(row["push_bps"], 2_506_752u64);
    assert_eq!(row["pull_bps"], 6_646_530_048u64);
    assert_eq!(row["second_growth_bps"], 224_540_160u64);
    assert_eq!(row["recheck_all_bytes"], 4_283_000_263_526_400u64);
    let c = find_case(&out, true, 2, 128, 64);
    assert_eq!(c["groups"], 3_576_477u64);
    assert_eq!(c["watches"], 447_060u64);
    assert_eq!(c["instances"], 139_707u64);
    assert_eq!(c["files"], 363_237u64);
    assert_eq!(c["renew_bps"], 1_330_609u64);
    assert_eq!(c["memory"], 1_433_999_018_372u64);
    assert_eq!(c["pool"], 7_886_182_134u64);
    assert_eq!(c["resources_fit"], true);
    assert_eq!(c["joint_device"], false);
    assert_eq!(c["second_growth_fit"], false);
    assert_eq!(c["each_change_fit"], false);
    let size32 = find_case(&out, true, 2, 128, 32);
    assert_eq!(size32["watches"], 894_120u64);
    assert_eq!(size32["memory"], 1_565_842_246_020u64);
    assert_eq!(size32["resources_fit"], false);
}

#[test]
fn renewal_extra_and_memory_adjacent_bounds() {
    let out = compare(&receipt(Some(117_655_227)), &generous()).unwrap();
    assert_eq!(find_case(&out, true, 2, 128, 4096)["resources_fit"], true);
    assert_eq!(find_case(&out, true, 2, 128, 8192)["resources_fit"], false);
    let exact = compare(&receipt(Some(3_837_361)), &generous()).unwrap();
    assert_eq!(find_case(&exact, true, 2, 128, 64)["resources_fit"], true);
    let short = compare(&receipt(Some(3_837_360)), &generous()).unwrap();
    assert_eq!(find_case(&short, true, 2, 128, 64)["resources_fit"], false);
    assert_eq!(find_case(&out, true, 2, 128, 16)["resources_fit"], true);
    assert_eq!(find_case(&out, true, 2, 128, 8)["resources_fit"], false);
}

#[test]
fn host_limits_are_unchanged_and_each_limit_binds_at_boundary() {
    let out = compare(&receipt(Some(117_655_227)), &generous()).unwrap();
    let base = find_case(&out, true, 2, 128, 64);
    let watches = base["watches"].as_u64().unwrap();
    let instances = base["instances"].as_u64().unwrap();
    let files = base["files"].as_u64().unwrap();
    for (name, value) in [
        ("watches", watches),
        ("instances", instances),
        ("files", files),
    ] {
        let mut ok = generous();
        match name {
            "watches" => ok.watches = value,
            "instances" => ok.instances = value,
            _ => ok.files = value,
        }
        let out = compare(&receipt(Some(117_655_227)), &ok).unwrap();
        assert_eq!(find_case(&out, true, 2, 128, 64)["resources_fit"], true);
        let mut tight = ok;
        match name {
            "watches" => tight.watches = value - 1,
            "instances" => tight.instances = value - 1,
            _ => tight.files = value - 1,
        }
        let out = compare(&receipt(Some(117_655_227)), &tight).unwrap();
        assert_eq!(find_case(&out, true, 2, 128, 64)["resources_fit"], false);
    }
    let mut ok = generous();
    ok.queue = 4;
    let out = compare(&receipt(Some(117_655_227)), &ok).unwrap();
    assert_eq!(find_case(&out, true, 2, 128, 64)["resources_fit"], true);
    ok.queue = 3;
    let out = compare(&receipt(Some(117_655_227)), &ok).unwrap();
    assert_eq!(find_case(&out, true, 2, 128, 64)["resources_fit"], false);
}

#[test]
fn failed_inherited_screens_and_clock_never_grant_joint_fit() {
    let out = compare(&receipt(None), &generous()).unwrap();
    for row in out["rows"].as_array().unwrap() {
        assert!(row["extra_bps"].is_null());
        for c in row["cases"].as_array().unwrap() {
            assert_eq!(c["resources_fit"], false);
            assert_eq!(c["joint_device"], false);
            assert_eq!(c["second_growth_fit"], false);
            assert_eq!(c["each_change_fit"], false);
        }
    }
    let out = compare(&receipt(Some(u64::MAX)), &generous()).unwrap();
    let row = find_row(&out, true, 2, 128);
    assert_eq!(row["extra_bps"].as_u64(), Some(u64::MAX));
    let c = find_case(&out, true, 2, 128, 64);
    assert_eq!(c["joint_device"], false);
    assert_eq!(c["second_growth_fit"], true);
    let huge = find_case(&out, true, 2, 128, 8192);
    assert_eq!(huge["each_change_fit"], true);
}

#[test]
fn malformed_receipts_and_overflows_are_rejected() {
    let good = receipt(Some(117_655_227));
    let check = |v: &Value| assert!(compare(v, &generous()).is_err());

    let mut bad_schema = good.clone();
    bad_schema["schema"] = json!("wrong");
    check(&bad_schema);
    let mut unverified = good.clone();
    unverified["verified"] = json!(false);
    check(&unverified);
    let mut missing = good.clone();
    missing["capacity"]["rows"][0]
        .as_object_mut()
        .unwrap()
        .remove("volumes");
    check(&missing);
    let mut zero = good.clone();
    zero["capacity"]["rows"][0]["resident_budget"] = json!(0);
    check(&zero);
    let mut negative = good.clone();
    negative["capacity"]["rows"][0]["pb"] = json!(-1);
    check(&negative);
    let mut duplicate_row = good.clone();
    duplicate_row["capacity"]["rows"][1] = duplicate_row["capacity"]["rows"][0].clone();
    check(&duplicate_row);
    let mut no_adaptive = good.clone();
    no_adaptive["capacity"]["rows"][0]["paths"][0]["adaptive"] = json!(false);
    check(&no_adaptive);
    let mut two_adaptive = good.clone();
    two_adaptive["capacity"]["rows"][0]["paths"]
        .as_array_mut()
        .unwrap()
        .push(good["capacity"]["rows"][0]["paths"][0].clone());
    check(&two_adaptive);
    let mut no_effective = good.clone();
    no_effective["capacity"]["rows"][0]["paths"][0]["passes"][0]["width"] = json!(4096);
    check(&no_effective);
    let mut two_effective = good.clone();
    let pass = two_effective["capacity"]["rows"][0]["paths"][0]["passes"][0].clone();
    two_effective["capacity"]["rows"][0]["paths"][0]["passes"]
        .as_array_mut()
        .unwrap()
        .push(pass);
    check(&two_effective);
    let mut missing_extra = good.clone();
    missing_extra["capacity"]["rows"][0]["paths"][0]["passes"][0]
        .as_object_mut()
        .unwrap()
        .remove("extra_bps");
    check(&missing_extra);
    let mut string_extra = good.clone();
    string_extra["capacity"]["rows"][0]["paths"][0]["passes"][0]["extra_bps"] = json!("null");
    check(&string_extra);
    let mut missing_wide = good.clone();
    missing_wide["capacity"]["rows"][0]["paths"][0]
        .as_object_mut()
        .unwrap()
        .remove("wide_map_bytes");
    check(&missing_wide);
    let overflow = receipt_rows(vec![
        json!({
            "dense": true, "pb": 2, "n": u64::MAX,
            "volumes": u64::MAX,
            "resident_budget": u64::MAX,
            "reload_guarded_bytes": u64::MAX,
            "restore_bps": u64::MAX,
            "budget_ns": 1u64,
            "paths": [{
                "adaptive": true,
                "wide_map_bytes": u64::MAX,
                "passes": [{
                    "mode": "Effective", "width": 512,
                    "requests_s": u64::MAX, "pool": u64::MAX,
                    "extra_bps": null,
                    "live_checks_s_if_linear": u64::MAX,
                }]
            }]
        }),
        row(false, 10, 128, None),
    ]);
    check(&overflow);
    let empty = receipt_rows(Vec::new());
    check(&empty);
}
