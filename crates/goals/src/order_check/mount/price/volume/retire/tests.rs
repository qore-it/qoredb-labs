use super::fixture::*;
use super::*;
use serde_json::{Value, json};

fn anchor(out: &Value) -> &Value {
    variant(out, true, 2, 128, 64, "high", "inline")
}

#[test]
fn anchor_prices_d059_dense_2pb_128_sites_g64_q138() {
    let prior = receipt();
    let out = compare(&prior, &samples()).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 40);
    assert_eq!(out["frontier_sha256"], plan::PIN);
    assert_eq!(out["conditional"], true);
    assert_eq!(out["limits"]["watches"], 524_288);
    assert!(out["assumptions"].as_array().unwrap().len() >= 5);
    let row = find_row(&out, true, 2, 128);
    assert_eq!(row["full_retry_bytes"], 19_227_264u64);
    assert_eq!(row["modes"]["inline"]["max_cut_ns"], ANCHOR_CUT);
    assert_eq!(row["modes"]["inline"]["max_selector_ns"], ANCHOR_SELECTOR);
    assert_eq!(row["modes"]["inline"]["max_cleanup_ns"], ANCHOR_CLEANUP);
    assert_eq!(row["modes"]["inline"]["max_occupied_ns"], ANCHOR_OCCUPIED);
    assert_eq!(
        row["modes"]["inline"]["max_foreground_ns"],
        ANCHOR_FOREGROUND
    );
    assert_eq!(row["modes"]["inline"]["max_total_ns"], ANCHOR_TOTAL);
    let case = find_case(&out, true, 2, 128, 64);
    assert_eq!(case["d055_resources_fit"], true);
    assert_eq!(case["free_bps"], FREE);
    assert_eq!(case["clock_fit"], false);

    let high = &case["rates"]["high"];
    assert_eq!(high["q"], 138);
    assert_eq!(high["inherited_traffic_bps"], 93_888_576u64);
    assert_eq!(high["selector_saving_bps"], 861_120);
    assert_eq!(high["capture_extra_bps"], 1_148_160);
    assert_eq!(high["conflict_retry_bytes"], 19_248_064u64);
    assert_eq!(high["conflict_extra_bps"], 1_328_116_416u64);
    assert_eq!(high["max_permitted_cut_ns"], 5_797_101u64);
    assert_eq!(high["max_permitted_selector_ns"], 11_594_202u64);
    assert_eq!(high["max_permitted_occupied_ns"], 23_188_405u64);
    assert_eq!(high["inherited_required_lanes"], 11);
    assert_eq!(high["inherited_strict_peak"], true);
    assert_eq!(high["pairs_needed_900"], 971);
    assert_eq!(high["pairs_needed_week"], 652_050);

    let inline = anchor(&out);
    assert_eq!(inline["traffic_bps"], 95_036_736u64);
    assert_eq!(inline["traffic_fit"], true);
    assert_eq!(inline["free_after_bps"], 18_781_130u64);
    assert_eq!(inline["inherited_fit"], true);
    assert_eq!(inline["resources_fit"], true);
    assert_eq!(inline["cut_fit"], true);
    assert_eq!(inline["selector_fit"], true);
    assert_eq!(inline["min_workers"], 1);
    assert_eq!(inline["min_credits"], 2);
    assert_eq!(inline["workers_fit"], true);
    assert_eq!(inline["credit_fit"], true);
    assert_eq!(inline["remaining_stall_ns"], 0);
    assert_eq!(inline["prebooked_credits"], 2);
    assert_eq!(inline["prebooked_fit"], true);
    assert_eq!(inline["single_preparer_fit"], true);
    assert_eq!(inline["one_stalled_credit_fit"], false);
    assert_eq!(inline["productive_pair_lanes"], 1);
    assert_eq!(inline["required_lanes"], 11);
    assert_eq!(inline["deadlines_fit"], true);
    assert_eq!(inline["deadline"]["pairs_per_lane_900"], 970);
    assert_eq!(inline["deadline"]["lanes_900"], 2);
    assert_eq!(inline["deadline"]["fit_900"], true);
    assert_eq!(inline["deadline"]["pairs_per_lane_week"], 652_050);
    assert_eq!(inline["deadline"]["lanes_week"], 1);
    assert_eq!(inline["deadline"]["fit_week"], true);
    assert_eq!(inline["headroom_watches"], 447_476u64);
    assert_eq!(inline["headroom_instances"], 139_759u64);
    assert_eq!(inline["headroom_files"], 363_401u64);
    assert_eq!(inline["headroom_queue"], 16);
    assert_eq!(inline["headroom_memory"], 1_535_880_031_108u64);
    assert_eq!(inline["headroom_limits_fit"], true);
    assert_eq!(inline["headroom_memory_fit"], true);
    assert_eq!(inline["headroom_fit"], true);
    assert_eq!(inline["private_staging_bytes"], 6_447_693_824u64);
    let grouped = &inline["grouped"];
    assert_eq!(grouped["min_members"], 62);
    assert_eq!(grouped["extra_bps"], 16_444_615u64);
    assert_eq!(grouped["free_after_bps"], 2_336_515u64);
    assert_eq!(grouped["neighbor_members"], 61);
    assert_eq!(grouped["neighbor_extra_bps"], 25_071_298u64);
    assert_eq!(grouped["neighbor_fit"], false);
    assert_eq!(grouped["dispersed_fit"], false);
    assert_eq!(inline["schedule_fit"], true);
    assert_eq!(inline["max_retries_per_million_useful"], 7070);
    let conflict = &inline["one_in_two_conflict"];
    assert_eq!(conflict["traffic_bps"], 1_423_153_152u64);
    assert_eq!(conflict["free_after_bps"], Value::Null);
    assert_eq!(conflict["fit"], false);
    assert_eq!(inline["joint_device"], false);

    let queued = variant(&out, true, 2, 128, 64, "high", "queued");
    assert_eq!(queued["min_credits"], 2);
    assert_eq!(queued["remaining_stall_ns"], 0);
    assert_eq!(queued["schedule_fit"], true);

    let low = &case["rates"]["low"];
    assert_eq!(low["q"], 105);
    assert_eq!(low["inherited_traffic_bps"], 71_436_960u64);
    assert_eq!(low["inherited_required_lanes"], 9);
    assert_eq!(low["modes"]["inline"]["traffic_bps"], 72_310_560u64);
    assert_eq!(low["modes"]["inline"]["free_after_bps"], 41_507_306u64);
}

#[test]
fn boundary_pairs_credits_reserve_and_headroom() {
    let prior = receipt();
    let check = |s: Vec<Sample>| compare(&prior, &s).unwrap();

    let over_cut = check(custom(|s| s.cut_ns += 1));
    let mode = anchor(&over_cut);
    assert_eq!(mode["cut_fit"], false);
    assert_eq!(mode["selector_fit"], true);
    assert_eq!(mode["schedule_fit"], false);

    let over_selector = check(custom(|s| {
        s.selector_ns += 1;
        s.foreground_ns = s.selector_ns;
    }));
    let mode = anchor(&over_selector);
    assert_eq!(mode["cut_fit"], true);
    assert_eq!(mode["selector_fit"], false);
    assert_eq!(mode["schedule_fit"], false);
    assert_eq!(mode["single_preparer_fit"], false);

    let over_foreground = check(custom(|s| s.foreground_ns += 1));
    let mode = anchor(&over_foreground);
    assert_eq!(mode["selector_fit"], true);
    assert_eq!(mode["schedule_fit"], true);
    assert_eq!(mode["single_preparer_fit"], false);

    let one_credit = check(custom(|s| s.occupied_ns = 11_594_202));
    let mode = anchor(&one_credit);
    assert_eq!(mode["min_credits"], 1);
    assert_eq!(mode["credit_fit"], true);
    assert_eq!(mode["one_stalled_credit_fit"], true);
    assert_eq!(mode["remaining_stall_ns"], 11_594_203u64);
    assert_eq!(mode["prebooked_credits"], 2);
    assert_eq!(mode["schedule_fit"], true);

    let two_credits = check(custom(|s| s.occupied_ns = 11_594_203));
    let mode = anchor(&two_credits);
    assert_eq!(mode["min_credits"], 2);
    assert_eq!(mode["credit_fit"], true);
    assert_eq!(mode["one_stalled_credit_fit"], false);
    assert_eq!(mode["remaining_stall_ns"], 11_594_202u64);
    assert_eq!(mode["schedule_fit"], true);

    let over_occ = check(custom(|s| {
        s.occupied_ns += 1;
        s.total_ns += 1;
    }));
    let mode = anchor(&over_occ);
    assert_eq!(mode["min_credits"], 3);
    assert_eq!(mode["credit_fit"], false);
    assert_eq!(mode["remaining_stall_ns"], Value::Null);
    assert_eq!(mode["prebooked_credits"], 3);
    assert_eq!(mode["schedule_fit"], false);

    let prebooked_over = check(custom(|s| {
        s.occupied_ns = 11_594_202;
        s.total_ns += 1;
    }));
    let mode = anchor(&prebooked_over);
    assert_eq!(mode["min_credits"], 1);
    assert_eq!(mode["credit_fit"], true);
    assert_eq!(mode["prebooked_credits"], 3);
    assert_eq!(mode["prebooked_fit"], false);
    assert_eq!(mode["schedule_fit"], true);

    let workers_two = check(custom(|s| s.cleanup_ns = 11_594_203));
    assert_eq!(anchor(&workers_two)["min_workers"], 2);
    assert_eq!(anchor(&workers_two)["workers_fit"], true);
    let workers_over = check(custom(|s| {
        s.cleanup_ns = 23_188_406;
        s.occupied_ns = s.cleanup_ns;
        s.total_ns = s.cleanup_ns;
    }));
    let mode = anchor(&workers_over);
    assert_eq!(mode["min_workers"], 3);
    assert_eq!(mode["workers_fit"], false);
    assert_eq!(mode["schedule_fit"], false);

    let tight = compare(&receipt_with_limit(447_475), &samples()).unwrap();
    let mode = anchor(&tight);
    assert_eq!(mode["inherited_fit"], true);
    assert_eq!(mode["headroom_limits_fit"], false);
    assert_eq!(mode["headroom_fit"], false);
    assert_eq!(mode["resources_fit"], false);
    assert_eq!(mode["schedule_fit"], false);
    assert_eq!(mode["grouped"]["dispersed_fit"], false);
    assert_eq!(mode["grouped"]["min_members"], Value::Null);
    assert_eq!(mode["max_retries_per_million_useful"], Value::Null);
    let exact = compare(&receipt_with_limit(447_476), &samples()).unwrap();
    let mode = anchor(&exact);
    assert_eq!(mode["headroom_limits_fit"], true);
    assert_eq!(mode["headroom_fit"], true);
    assert_eq!(mode["schedule_fit"], true);

    let extra_lane = check(custom(|s| {
        s.foreground_ns = 130_000_000;
        s.total_ns = s.foreground_ns;
    }));
    let mode = anchor(&extra_lane);
    assert_eq!(mode["productive_pair_lanes"], 12);
    assert_eq!(mode["required_lanes"], 12);
    assert_eq!(mode["headroom_watches"], 447_508u64);
    assert_eq!(mode["headroom_instances"], 139_763u64);
    assert_eq!(mode["headroom_files"], 363_413u64);
    assert_eq!(mode["headroom_queue"], 16);
    assert_eq!(
        mode["headroom_memory"],
        1_535_812_922_244u64 + 128 * 64 * 1024 * 1024 + 2 * 128 * 256 * 1024
    );
    assert_eq!(
        mode["private_staging_bytes"],
        2 * 14 * 64 * (PACK + KEY_TRUE + 8192)
    );
    assert_eq!(mode["schedule_fit"], true);
    assert_eq!(mode["prebooked_fit"], false);
    assert_eq!(mode["single_preparer_fit"], false);

    let mut clock = receipt();
    case_mut(row_mut(&mut clock, true, 2, 128), 64)["clock_fit"] = json!(true);
    let clocked = compare(&clock, &samples()).unwrap();
    assert_eq!(anchor(&clocked)["joint_device"], true);
    assert_eq!(anchor(&clocked)["schedule_fit"], true);
    let unclocked = check(samples());
    assert_eq!(anchor(&unclocked)["joint_device"], false);
}

#[test]
fn order_fixture_size_and_worst_metrics_are_preserved() {
    let prior = receipt();
    let out = compare(&prior, &samples()).unwrap();
    let mut reversed = samples();
    reversed.reverse();
    let other = compare(&prior, &reversed).unwrap();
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

    let mut mixed = samples();
    mixed.push(Sample {
        total_ns: ANCHOR_TOTAL + 1000,
        ..base_sample(true, false)
    });
    let worst = compare(&prior, &mixed).unwrap();
    let row = find_row(&worst, true, 2, 128);
    assert_eq!(row["modes"]["inline"]["max_total_ns"], ANCHOR_TOTAL + 1000);
    assert_eq!(row["modes"]["inline"]["max_cut_ns"], ANCHOR_CUT);
    assert_eq!(row["modes"]["queued"]["max_total_ns"], ANCHOR_TOTAL);

    let bytes = serde_json::to_vec(&out).unwrap().len();
    assert!(bytes < 3_000_000, "receipt too large: {bytes}");
    let prior_bytes = serde_json::to_vec(&prior).unwrap().len();
    assert!(prior_bytes < 3_000_000, "fixture too large: {prior_bytes}");
}
