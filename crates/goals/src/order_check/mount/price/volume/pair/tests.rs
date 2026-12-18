use super::fixture::*;
use super::*;
use serde_json::{Value, json};

fn with_case(change: impl FnOnce(&mut Value)) -> Value {
    let mut prior = receipt();
    change(case_mut(row_mut(&mut prior, true, 2, 128), 64));
    compare(&prior, &samples()).unwrap()
}

fn anchor_variant<'a>(out: &'a Value, rate: &str, mode: &str) -> &'a Value {
    variant(out, true, 2, 128, 64, rate, mode)
}

#[test]
fn anchor_prices_d057_dense_2pb_128_sites_g64_q138() {
    let out = compare(&receipt(), &samples()).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 40);
    assert_eq!(out["frontier_sha256"], plan::PIN);
    assert_eq!(out["conditional"], true);
    assert_eq!(out["limits"]["watches"], 524_288);
    assert!(out["assumptions"].as_array().unwrap().len() >= 5);
    let row = find_row(&out, true, 2, 128);
    assert_eq!(row["full_retry_bytes"], 19_227_264u64);
    assert_eq!(row["modes"]["shared"]["max_cut_ns"], EARLY_CUT);
    assert_eq!(row["modes"]["shared"]["max_peak_cut_ns"], EARLY_CUT);
    assert_eq!(row["modes"]["shared"]["max_total_ns"], EARLY_TOTAL);
    assert_eq!(row["modes"]["serial"]["max_cut_ns"], 2 * EARLY_CUT);
    assert_eq!(row["modes"]["serial"]["max_peak_cut_ns"], EARLY_CUT);
    let case = find_case(&out, true, 2, 128, 64);
    assert_eq!(case["d055_resources_fit"], true);
    assert_eq!(case["free_bps"], FREE);
    assert_eq!(case["clock_fit"], false);

    let high = &case["rates"]["high"];
    assert_eq!(high["q"], 138);
    assert_eq!(high["inherited_traffic_bps"], 94_749_696u64);
    assert_eq!(high["selector_saving_bps"], 861_120);
    assert_eq!(high["max_permitted_cut_ns"], 11_594_202);
    assert_eq!(high["max_permitted_peak_cut_ns"], 5_797_101);
    assert_eq!(high["pairs_needed_900"], 971);
    assert_eq!(high["pairs_needed_week"], 652_050);
    assert_eq!(high["conflict_extra_bps"], 1_326_681_216u64);

    let shared = &high["modes"]["shared"];
    assert_eq!(shared["traffic_bps"], 93_888_576u64);
    assert_eq!(shared["traffic_fit"], true);
    assert_eq!(shared["free_after_bps"], 19_929_290u64);
    assert_eq!(shared["productive_pair_lanes"], 9);
    assert_eq!(shared["required_lanes"], 9);
    assert_eq!(shared["single_pair_lane_fit"], false);
    assert_eq!(shared["cut_fit"], true);
    assert_eq!(shared["peak_cut_fit"], true);
    assert_eq!(shared["strict_peak_intersection"], true);
    assert_eq!(shared["headroom_watches"], 447_348);
    assert_eq!(shared["headroom_instances"], 139_743);
    assert_eq!(shared["headroom_files"], 363_345);
    assert_eq!(shared["headroom_queue"], 16);
    assert_eq!(shared["headroom_memory"], 1_518_633_053_060u64);
    assert_eq!(shared["headroom_limits_fit"], true);
    assert_eq!(shared["headroom_memory_fit"], true);
    assert_eq!(shared["headroom_fit"], true);
    assert_eq!(shared["private_staging_bytes"], 4_463_788_032u64);
    assert_eq!(shared["resources_fit"], true);
    assert_eq!(shared["schedule_fit"], true);
    assert_eq!(shared["joint_device"], false);
    let deadline = &shared["deadline"];
    assert_eq!(deadline["pairs_per_lane_900"], 109);
    assert_eq!(deadline["lanes_900"], 9);
    assert_eq!(deadline["fit_900"], true);
    assert_eq!(deadline["pairs_per_lane_week"], 73_571);
    assert_eq!(deadline["lanes_week"], 9);
    assert_eq!(deadline["fit_week"], true);
    let grouped = &shared["grouped"];
    assert_eq!(grouped["min_members"], 64);
    assert_eq!(grouped["extra_bps"], 0);
    assert_eq!(grouped["free_after_bps"], 19_929_290u64);
    assert_eq!(grouped["neighbor_members"], 63);
    assert_eq!(grouped["neighbor_extra_bps"], 8_091_795u64);
    assert_eq!(grouped["neighbor_fit"], false);
    assert_eq!(grouped["dispersed_fit"], false);
    assert_eq!(shared["max_retries_per_million_useful"], 7_506);
    let conflict = &shared["one_in_two_conflict"];
    assert_eq!(conflict["traffic_bps"], 1_421_430_912u64);
    assert_eq!(conflict["free_after_bps"], Value::Null);
    assert_eq!(conflict["fit"], false);

    let serial = &high["modes"]["serial"];
    assert_eq!(serial["traffic_bps"], 94_749_696u64);
    assert_eq!(serial["free_after_bps"], 19_068_170u64);
    assert_eq!(serial["productive_pair_lanes"], 9);
    assert_eq!(serial["required_lanes"], 9);
    assert_eq!(serial["headroom_memory"], 1_518_633_053_060u64);
    assert_eq!(serial["grouped"]["min_members"], 64);
    assert_eq!(serial["grouped"]["neighbor_members"], 63);
    assert_eq!(serial["grouped"]["neighbor_fit"], false);
    assert_eq!(serial["max_retries_per_million_useful"], 7_186);
    assert_eq!(
        serial["one_in_two_conflict"]["traffic_bps"],
        1_421_430_912u64
    );

    let low = &case["rates"]["low"];
    assert_eq!(low["q"], 105);
    assert_eq!(low["inherited_traffic_bps"], 72_092_160u64);
    assert_eq!(low["selector_saving_bps"], 655_200);
    assert_eq!(low["pairs_needed_900"], 739);
    assert_eq!(low["pairs_needed_week"], 496_125);
    let low_shared = &low["modes"]["shared"];
    assert_eq!(low_shared["traffic_bps"], 71_436_960u64);
    assert_eq!(low_shared["free_after_bps"], 42_380_906u64);
    assert_eq!(low_shared["productive_pair_lanes"], 7);
    assert_eq!(low_shared["required_lanes"], 7);
    assert_eq!(low_shared["headroom_watches"], 447_284);
    assert_eq!(low_shared["headroom_memory"], 1_501_453_183_876u64);
    assert_eq!(low_shared["deadline"]["pairs_per_lane_900"], 109);
    assert_eq!(low_shared["deadline"]["lanes_900"], 7);
    assert_eq!(low_shared["deadline"]["pairs_per_lane_week"], 73_571);
    assert_eq!(low_shared["deadline"]["lanes_week"], 7);
    assert_eq!(low_shared["max_retries_per_million_useful"], 20_978);
}

#[test]
fn clock_joint_and_cut_peak_boundaries_are_separate() {
    let clock = with_case(|c| c["clock_fit"] = json!(true));
    let shared = anchor_variant(&clock, "high", "shared");
    assert_eq!(shared["joint_device"], true);
    assert_eq!(shared["schedule_fit"], true);
    assert_eq!(
        anchor_variant(&clock, "high", "serial")["joint_device"],
        true
    );

    let exact = compare(
        &receipt(),
        &custom(true, true, EARLY_TOTAL, 11_594_202, 5_797_101),
    )
    .unwrap();
    let shared = anchor_variant(&exact, "high", "shared");
    assert_eq!(shared["cut_fit"], true);
    assert_eq!(shared["peak_cut_fit"], true);
    assert_eq!(shared["schedule_fit"], true);
    assert_eq!(shared["strict_peak_intersection"], true);

    let over = compare(
        &receipt(),
        &custom(true, true, EARLY_TOTAL, 11_594_203, 5_797_101),
    )
    .unwrap();
    let shared = anchor_variant(&over, "high", "shared");
    assert_eq!(shared["cut_fit"], false);
    assert_eq!(shared["peak_cut_fit"], true);
    assert_eq!(shared["schedule_fit"], false);
    assert_eq!(shared["strict_peak_intersection"], false);

    let peak = compare(
        &receipt(),
        &custom(true, true, EARLY_TOTAL, 11_594_202, 5_797_102),
    )
    .unwrap();
    let shared = anchor_variant(&peak, "high", "shared");
    assert_eq!(shared["cut_fit"], true);
    assert_eq!(shared["peak_cut_fit"], false);
    assert_eq!(shared["schedule_fit"], true);
    assert_eq!(shared["strict_peak_intersection"], false);

    let single_lane = compare(&receipt(), &custom(true, true, 10_000_000, 1_000, 1_000)).unwrap();
    let shared = anchor_variant(&single_lane, "high", "shared");
    assert_eq!(shared["required_lanes"], 1);
    assert_eq!(shared["single_pair_lane_fit"], true);
    assert_eq!(shared["schedule_fit"], true);
}

#[test]
fn traffic_free_d055_headroom_and_deadline_boundaries() {
    let fit = with_case(|c| c["free_bps"] = json!(93_888_576u64));
    let shared = anchor_variant(&fit, "high", "shared");
    let serial = anchor_variant(&fit, "high", "serial");
    assert_eq!(shared["traffic_fit"], true);
    assert_eq!(shared["free_after_bps"], 0);
    assert_eq!(serial["traffic_fit"], false);
    assert_eq!(serial["free_after_bps"], Value::Null);
    assert_eq!(serial["resources_fit"], false);
    assert_eq!(serial["schedule_fit"], false);
    assert_eq!(shared["grouped"]["min_members"], 64);
    assert_eq!(shared["grouped"]["neighbor_members"], 63);
    assert_eq!(shared["grouped"]["neighbor_fit"], false);

    let short = with_case(|c| c["free_bps"] = json!(93_888_575u64));
    let shared = anchor_variant(&short, "high", "shared");
    assert_eq!(shared["traffic_fit"], false);
    assert_eq!(shared["free_after_bps"], Value::Null);
    assert_eq!(shared["resources_fit"], false);
    assert_eq!(shared["schedule_fit"], false);
    assert_eq!(shared["grouped"]["min_members"], Value::Null);
    assert_eq!(shared["grouped"]["dispersed_fit"], false);

    let inherited = with_case(|c| c["free_bps"] = json!(94_749_696u64));
    assert_eq!(
        anchor_variant(&inherited, "high", "serial")["free_after_bps"],
        0
    );
    assert_eq!(
        anchor_variant(&inherited, "high", "shared")["free_after_bps"],
        861_120
    );

    let none = with_case(|c| c["free_bps"] = Value::Null);
    assert_eq!(
        anchor_variant(&none, "high", "shared")["traffic_fit"],
        false
    );

    let no_d055 = with_case(|c| c["d055_resources_fit"] = json!(false));
    let shared = anchor_variant(&no_d055, "high", "shared");
    assert_eq!(shared["traffic_fit"], true);
    assert_eq!(shared["resources_fit"], false);
    assert_eq!(shared["schedule_fit"], false);
    assert_eq!(shared["strict_peak_intersection"], false);

    let mut memory = receipt();
    row_mut(&mut memory, true, 2, 128)["resident_budget"] = json!(1_518_633_053_060u64);
    let out = compare(&memory, &samples()).unwrap();
    assert_eq!(
        anchor_variant(&out, "high", "shared")["headroom_memory_fit"],
        true
    );
    row_mut(&mut memory, true, 2, 128)["resident_budget"] = json!(1_518_633_053_059u64);
    let out = compare(&memory, &samples()).unwrap();
    let shared = anchor_variant(&out, "high", "shared");
    assert_eq!(shared["headroom_memory_fit"], false);
    assert_eq!(shared["headroom_fit"], false);
    assert_eq!(shared["schedule_fit"], false);

    let mut limits = receipt();
    limits["capacity"]["limits"]["watches"] = json!(447_348);
    let out = compare(&limits, &samples()).unwrap();
    assert_eq!(
        anchor_variant(&out, "high", "shared")["headroom_limits_fit"],
        true
    );
    limits["capacity"]["limits"]["watches"] = json!(447_347);
    let out = compare(&limits, &samples()).unwrap();
    let shared = anchor_variant(&out, "high", "shared");
    assert_eq!(shared["headroom_limits_fit"], false);
    assert_eq!(shared["schedule_fit"], false);

    let before = compare(
        &receipt(),
        &custom(true, true, 92_753_623, 1_000_000, 500_000),
    )
    .unwrap();
    let shared = anchor_variant(&before, "high", "shared");
    assert_eq!(shared["productive_pair_lanes"], 8);
    assert_eq!(shared["required_lanes"], 9);
    let after = compare(
        &receipt(),
        &custom(true, true, 92_753_624, 1_000_000, 500_000),
    )
    .unwrap();
    assert_eq!(
        anchor_variant(&after, "high", "shared")["productive_pair_lanes"],
        9
    );

    let exact_deadline = compare(&receipt(), &custom(true, true, 11_250_000_000, 1, 1)).unwrap();
    let shared = anchor_variant(&exact_deadline, "high", "shared");
    assert_eq!(shared["deadline"]["pairs_per_lane_900"], 1);
    assert_eq!(shared["deadline"]["lanes_900"], 971);
    assert_eq!(shared["required_lanes"], 971);
    assert_eq!(shared["headroom_memory_fit"], false);
    assert_eq!(shared["schedule_fit"], false);
    let no_deadline = compare(&receipt(), &custom(true, true, 11_250_000_001, 1, 1)).unwrap();
    let shared = anchor_variant(&no_deadline, "high", "shared");
    assert_eq!(shared["deadline"]["pairs_per_lane_900"], 0);
    assert_eq!(shared["deadline"]["lanes_900"], Value::Null);
    assert_eq!(shared["required_lanes"], Value::Null);
    assert_eq!(shared["headroom_watches"], Value::Null);
    assert_eq!(shared["private_staging_bytes"], Value::Null);
    assert_eq!(shared["schedule_fit"], false);
    assert_eq!(shared["grouped"]["min_members"], Value::Null);
    assert_eq!(shared["grouped"]["dispersed_fit"], false);
}

#[test]
fn order_fixture_size_and_worst_metrics_are_preserved() {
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

    let mut mixed = samples();
    mixed.push(Sample {
        dense: true,
        shared: true,
        total_ns: EARLY_TOTAL + 1,
        cut_ns: 100,
        peak_cut_ns: 100,
        delivery_ns: 200,
        selector_ns: 300,
    });
    mixed.push(Sample {
        dense: true,
        shared: true,
        total_ns: 5_000_000,
        cut_ns: 4_000_000,
        peak_cut_ns: 3_600_000,
        delivery_ns: 4_500_000,
        selector_ns: 4_800_000,
    });
    let worst = compare(&receipt(), &mixed).unwrap();
    let row = find_row(&worst, true, 2, 128);
    assert_eq!(row["modes"]["shared"]["max_total_ns"], EARLY_TOTAL + 1);
    assert_eq!(row["modes"]["shared"]["max_cut_ns"], 4_000_000);
    assert_eq!(row["modes"]["shared"]["max_peak_cut_ns"], 3_600_000);

    let bytes = serde_json::to_vec(&out).unwrap().len();
    assert!(bytes < 3_000_000, "receipt too large: {bytes}");
    let prior_bytes = serde_json::to_vec(&receipt()).unwrap().len();
    assert!(prior_bytes < 3_000_000, "fixture too large: {prior_bytes}");
}

#[test]
fn cleanup_can_block_the_selector_after_readers_resume() {
    let mut v = samples();
    let i = v.iter().position(|x| x.dense && x.shared).unwrap();
    for (delivery, selector, serialized, detached) in [
        (7_000_000, 11_594_202, true, true),
        (7_000_000, 11_594_203, false, true),
        (11_594_203, 19_000_000, false, false),
        (7_000_000, 22_000_000, false, true),
    ] {
        v[i].delivery_ns = delivery;
        v[i].selector_ns = selector;
        let out = compare(&receipt(), &v).unwrap();
        let case = anchor_variant(&out, "high", "shared");
        assert_eq!(case["strict_peak_intersection"], true);
        assert_eq!(case["selector_fit"], serialized);
        assert_eq!(case["detached_fit"], detached);
        assert_eq!(
            case["retire_lanes"],
            (138 * (selector - delivery)).div_ceil(1_600_000_000)
        );
    }
    v[i].delivery_ns = v[i].selector_ns + 1;
    assert!(compare(&receipt(), &v).is_err());
}
