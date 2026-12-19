use super::fixture::*;
use super::*;
use serde_json::{Value, json};

fn find<'a>(out: &'a Value, dense: bool, pb: u64, n: u64, g: u64, rate: &str) -> &'a Value {
    out["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| {
            r["dense"].as_bool() == Some(dense)
                && r["pb"].as_u64() == Some(pb)
                && r["n"].as_u64() == Some(n)
                && r["g"].as_u64() == Some(g)
                && r["rate"].as_str() == Some(rate)
        })
        .unwrap()
}

#[test]
fn anchor_prices_d060_dense_2pb_128_sites_g64_q138() {
    let prior = receipt();
    let out = compare(&prior).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 960);
    assert_eq!(out["frontier_sha256"], plan::PIN);
    assert_eq!(out["conditional"], true);
    assert_eq!(out["limits"]["watches"], LIMIT_WATCHES);
    let profiles = out["profiles"].as_array().unwrap();
    assert_eq!(profiles[0]["prep_ns"], SPARSE_PREP);
    assert_eq!(profiles[0]["selector_ns"], SPARSE_SELECTOR);
    assert_eq!(profiles[0]["tail_ns"], SPARSE_TAIL);
    assert_eq!(profiles[0]["cut_ns"], SPARSE_CUT);
    assert_eq!(profiles[1]["prep_ns"], DENSE_PREP);
    assert_eq!(profiles[1]["selector_ns"], DENSE_SELECTOR);
    assert_eq!(profiles[1]["tail_ns"], DENSE_TAIL);
    assert_eq!(profiles[1]["cut_ns"], DENSE_CUT);
    let row = anchor_out(&out, "high");
    assert_eq!(row["dense"], true);
    assert_eq!(row["pb"], 2);
    assert_eq!(row["n"], 128);
    assert_eq!(row["g"], 64);
    assert_eq!(row["rate"], "high");
    assert_eq!(row["q"], HIGH_Q);
    assert_eq!(row["prep_ns"], DENSE_PREP);
    assert_eq!(row["selector_ns"], DENSE_SELECTOR);
    assert_eq!(row["tail_ns"], DENSE_TAIL);
    assert_eq!(row["cut_ns"], DENSE_CUT);
    assert_eq!(row["required_lanes"], P);
    assert_eq!(row["min_members"], FLOOR);
    assert_eq!(row["free_after_bps"], FREE);
    assert_eq!(row["conflict_retry_bytes"], CONFLICT_RETRY);
    assert_eq!(row["clock_fit"], false);

    for split in ["split", "pool"] {
        let variant = &row[split];
        assert_eq!(variant["slots"], 15);
        assert_eq!(
            variant["displaced_claims"],
            if split == "split" { 4 } else { 15 }
        );
        assert_eq!(variant["scratch_bytes"], 7_439_646_720u64);
        assert_eq!(variant["restart_roles"], 30);
        assert_eq!(variant["stalled_jobs"], 1);
        assert_eq!(
            variant["headroom_watches"],
            if split == "split" { 447_540 } else { 447_892 }
        );
        assert_eq!(
            variant["headroom_instances"],
            if split == "split" { 139_767 } else { 139_811 }
        );
        assert_eq!(
            variant["headroom_files"],
            if split == "split" { 363_433 } else { 363_609 }
        );
        assert_eq!(variant["headroom_queue"], 16);
        assert_eq!(
            variant["headroom_memory"],
            if split == "split" {
                1_535_947_139_972u64
            } else {
                1_536_316_238_724u64
            }
        );
        assert_eq!(variant["headroom_limits_fit"], true);
        assert_eq!(variant["headroom_memory_fit"], true);
        assert_eq!(variant["headroom_fit"], true);
        assert_eq!(variant["resources_fit"], true);
        assert_eq!(variant["fit"], true);
        assert_eq!(variant["joint_device"], false);
        assert_eq!(variant["single_preparer_fit"], false);

        let base = &variant["baseline"];
        assert_eq!(base["wait_ns"], 0);
        assert_eq!(base["workers"], 2);
        assert_eq!(base["total_ns"], 137_876_806u64);
        assert_eq!(base["cadence_ns"], 11_152_530u64);
        assert_eq!(base["R_900"], 64_547);
        assert_eq!(base["H_900"], 1_001);
        assert_eq!(base["m_900"], 63);
        assert_eq!(base["R_week"], 43_383_866);
        assert_eq!(base["H_week"], 677_864);
        assert_eq!(base["m_week"], 62);
        assert_eq!(base["min_useful"], 63);
        assert_eq!(base["extra_bps"], 8_091_795u64);
        assert_eq!(base["free_after_extra_bps"], 10_689_335u64);
        assert_eq!(base["fit"], true);
        assert_eq!(base["max_wait_m_ns"], 2_307_690u64);
        assert_eq!(base["max_wait_full_ns"], 3_719_958u64);
        assert_eq!(base["max_retry_pairs_per_million_due"], 3_042);

        let wait1 = &variant["wait_1ms"];
        assert_eq!(wait1["total_ns"], 138_876_806u64);
        assert_eq!(wait1["cadence_ns"], 11_243_440u64);
        assert_eq!(wait1["R_900"], 64_025);
        assert_eq!(wait1["H_900"], 990);
        assert_eq!(wait1["min_useful"], 63);
        assert_eq!(wait1["fit"], true);

        let wait5 = &variant["wait_5ms"];
        assert_eq!(wait5["total_ns"], 142_876_806u64);
        assert_eq!(wait5["cadence_ns"], 11_607_076u64);
        assert_eq!(wait5["R_900"], 62_019);
        assert_eq!(wait5["H_900"], 968);
        assert_eq!(wait5["m_900"], 65);
        assert_eq!(wait5["min_useful"], 65);
        assert_eq!(wait5["extra_bps"], Value::Null);
        assert_eq!(wait5["fit"], false);

        let one = &variant["one_worker"];
        assert_eq!(one["workers"], 1);
        assert_eq!(one["cadence_ns"], 15_198_976u64);
        assert_eq!(one["R_900"], 47_363);
        assert_eq!(one["H_900"], 737);
        assert_eq!(one["m_900"], 85);
        assert_eq!(one["min_useful"], 85);
        assert_eq!(one["fit"], false);
    }

    let low = anchor_out(&out, "low");
    assert_eq!(low["q"], LOW_Q);
    assert_eq!(low["split"]["fit"], true);
    assert_eq!(low["split"]["baseline"]["min_useful"], 62);
}

#[test]
fn grouped_floor_and_member_limit_are_explicit() {
    let prior = receipt();
    let out = compare(&prior).unwrap();
    let small = find(&out, true, 2, 128, 32, "high");
    assert_eq!(small["min_members"], FLOOR);
    assert_eq!(small["split"]["fit"], false);
    assert_eq!(small["split"]["baseline"]["min_useful"], 62);
    assert_eq!(small["split"]["baseline"]["fit"], false);
    assert_eq!(small["split"]["baseline"]["extra_bps"], Value::Null);
    assert_eq!(small["split"]["baseline"]["max_wait_m_ns"], Value::Null);
    assert_eq!(small["pool"]["fit"], false);
    assert_eq!(small["pool"]["joint_device"], false);
    assert_eq!(small["pool"]["single_preparer_fit"], false);

    let edge = find(&out, true, 2, 128, 64, "high");
    assert_eq!(edge["split"]["baseline"]["min_useful"], 63);
    assert_eq!(
        edge["split"]["baseline"]["free_after_extra_bps"],
        10_689_335u64
    );
}

#[test]
fn deterministic_profile_maxima_and_input_order() {
    let prior = receipt();
    let out = compare(&prior).unwrap();
    assert_eq!(out, compare(&prior).unwrap());

    let mut changed = receipt();
    changed["histories"][1]["arms"][1]["windows"] = json!([{
        "events": [
            {"foreground_ns": 210, "selector_ns": 10, "occupied_ns": 30, "cut_ns": 5},
            {"foreground_ns": 150, "selector_ns": 50, "occupied_ns": 110, "cut_ns": 40},
        ]
    }]);
    let measured = compare(&changed).unwrap();
    assert_eq!(measured["profiles"][1]["prep_ns"], 200);
    assert_eq!(measured["profiles"][1]["selector_ns"], 50);
    assert_eq!(measured["profiles"][1]["tail_ns"], 60);
    assert_eq!(measured["profiles"][1]["cut_ns"], 40);
    let row = anchor_out(&measured, "high");
    assert_eq!(row["prep_ns"], 200);
    assert_eq!(row["selector_ns"], 50);
    assert_eq!(row["tail_ns"], 60);
    assert_eq!(row["cut_ns"], 40);

    let mut swapped = receipt();
    let rows = swapped["capacity"]["rows"].as_array_mut().unwrap();
    let first = rows[0].clone();
    let second = rows[1].clone();
    rows.swap(0, 1);
    let ordered = compare(&swapped).unwrap();
    assert_eq!(ordered["rows"][0]["n"], second["n"]);
    assert_eq!(ordered["rows"][0]["pb"], second["pb"]);
    assert_eq!(ordered["rows"][24]["n"], first["n"]);
    assert_eq!(ordered["rows"][24]["pb"], first["pb"]);
    assert_eq!(ordered["rows"][8]["g"], 64);
    assert_eq!(ordered["rows"][8]["rate"], "low");
    assert_eq!(ordered["rows"][9]["g"], 64);
    assert_eq!(ordered["rows"][9]["rate"], "high");
}

#[test]
fn clock_fit_is_kept_separate_from_fit() {
    let mut clocked = receipt();
    case_mut(row_mut(&mut clocked, true, 2, 128), 64)["clock_fit"] = json!(true);
    let out = compare(&clocked).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["clock_fit"], true);
    assert_eq!(row["split"]["fit"], true);
    assert_eq!(row["split"]["joint_device"], true);
    assert_eq!(row["pool"]["fit"], true);
    assert_eq!(row["pool"]["joint_device"], true);

    let mut failed = clocked;
    queued_mut(row_mut(&mut failed, true, 2, 128), 64, "high")["resources_fit"] = json!(false);
    let out = compare(&failed).unwrap();
    let row = anchor_out(&out, "high");
    assert_eq!(row["clock_fit"], true);
    assert_eq!(row["split"]["fit"], false);
    assert_eq!(row["split"]["joint_device"], false);
    assert_eq!(row["pool"]["fit"], false);
    assert_eq!(row["pool"]["joint_device"], false);
}

#[test]
fn output_is_compact() {
    let out = compare(&receipt()).unwrap();
    let bytes = serde_json::to_vec(&out).unwrap().len();
    assert!(bytes < 4_000_000, "admission receipt too large: {bytes}");
}
