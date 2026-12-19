use super::super::super::plan;
use super::*;
use serde_json::{Value, json};

const P: u64 = 11;
const FLOOR: u64 = 63;
const H900: u64 = 1001;
const HWEEK: u64 = 677_864;
const FREE: u64 = 18_781_130;
const GUARDED: u64 = 3_694_080;
const RETRY: u64 = 19_248_064;
const N: u64 = P + 4;
const PREP: u64 = 115_644_850;
const ANCHOR: usize = 705;
const GROUP_SIZES: [u64; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
const SITE_COUNTS: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];

fn receipt() -> Value {
    let mut rows = Vec::with_capacity(960);
    for dense in [false, true] {
        for pb in [2u64, 10] {
            for n in SITE_COUNTS {
                for g in GROUP_SIZES {
                    for (rate, q) in [("low", 105u64), ("high", 138u64)] {
                        rows.push(json!({
                            "dense": dense, "pb": pb, "n": n, "g": g, "rate": rate, "q": q,
                            "prep_ns": PREP, "guarded_pack_bytes": GUARDED,
                            "conflict_retry_bytes": RETRY, "free_after_bps": FREE,
                            "clock_fit": false, "required_lanes": P,
                            "pool": {
                                "fit": true, "slots": N, "headroom_fit": true, "resources_fit": true,
                                "baseline": {"min_useful": FLOOR, "H_900": H900, "H_week": HWEEK},
                            }
                        }));
                    }
                }
            }
        }
    }
    json!({
        "schema": "qoredb-goals/verify-admit/v1", "verified": true, "qualification": "none",
        "capacity": {
            "conditional": true, "frontier_sha256": plan::PIN, "device_ns": 646_641,
            "rows": rows,
        }
    })
}

fn anchor_mut(receipt: &mut Value) -> &mut Value {
    &mut receipt["capacity"]["rows"][ANCHOR]
}

fn samples() -> Vec<Sample> {
    let mut out = Vec::new();
    for dense in [false, true] {
        for arm in 0..3 {
            out.push(Sample {
                dense,
                arm,
                first_ns: 1_000_000,
                cut_ns: 2_000_000,
                peak_ns: 1_000_000,
                selector_ns: 3_000_000,
                cleanup_ns: 4_000_000,
                settle_ns: 6_000_000,
                packed_ns: 18_000_000,
                reservation_ns: 21_000_000,
            });
        }
    }
    out
}

fn anchor(out: &Value) -> &Value {
    &out["rows"][ANCHOR]
}

#[test]
fn anchor_optimistic_screen_and_compactness() {
    let out = compare(&receipt(), &samples()).unwrap();
    assert_eq!(out["rows"].as_array().unwrap().len(), 960);
    assert_eq!(out["qualification"], "none");
    assert_eq!(out["sustained_calendar"], false);
    assert!(serde_json::to_vec(&out).unwrap().len() < 4_000_000);
    let row = anchor(&out);
    assert_eq!(row["q"], 138);
    assert_eq!(row["required_lanes"], P);
    assert_eq!(row["slots"], N);
    assert_eq!(row["held"]["marker_bps"], 861_120);
    assert_eq!(row["pinned"]["marker_bps"], 861_120);
    assert_eq!(row["wave"]["marker_bps"], 0);
    assert_eq!(row["held"]["live_pair_capacity"], 7);
    assert_eq!(row["wave"]["live_pair_capacity"], 14);
    assert_eq!(row["held"]["step_ns"], 3_000_000);
    assert_eq!(row["held"]["H_900"], H900);
    assert_eq!(row["held"]["H_week"], HWEEK);
    assert_eq!(row["held"]["min_useful"], 63);
    assert_eq!(row["held"]["extra_bps"], 8_091_795);
    assert_eq!(row["held"]["residual_bps"], 9_828_215);
    assert_eq!(row["wave"]["residual_bps"], 10_689_335);
    assert_eq!(
        row["held"]["max_full_role_retries_per_million_useful"],
        3_700
    );
    for arm in ["held", "pinned", "wave"] {
        assert_eq!(row[arm]["first_response_fit"], true);
        assert_eq!(row[arm]["selector_fit"], true);
        assert_eq!(row[arm]["cut_fit"], true);
        assert_eq!(row[arm]["fit"], true);
        assert_eq!(row[arm]["optimistic_fit"], true);
        assert_eq!(row[arm]["joint_device"], false);
        assert_eq!(row[arm]["single_preparer_fit"], false);
    }
    let mut slow = samples();
    for s in &mut slow {
        s.first_ns = 6_000_000;
    }
    let out = compare(&receipt(), &slow).unwrap();
    let row = anchor(&out);
    assert_eq!(row["held"]["first_response_fit"], false);
    assert_eq!(row["held"]["fit"], true);
}

#[test]
fn refusal_from_d060_and_schema() {
    let mut prior = receipt();
    anchor_mut(&mut prior)["pool"]["fit"] = json!(false);
    let out = compare(&prior, &samples()).unwrap();
    let row = anchor(&out);
    assert_eq!(row["inherited_fit"], false);
    for arm in ["held", "pinned", "wave"] {
        assert_eq!(row[arm]["fit"], false);
        assert_eq!(row[arm]["optimistic_fit"], false);
        assert_eq!(row[arm]["joint_device"], false);
        assert_eq!(row[arm]["selector_fit"], true);
    }
    assert_eq!(row["wave"]["barrier"]["serial_drain"]["fit"], false);
    assert_eq!(row["wave"]["barrier"]["pipelined_drain"]["fit"], false);
    assert_eq!(row["wave"]["barrier"]["ideal_hypothetical"]["fit"], false);
    let mut qualified = receipt();
    qualified["qualification"] = json!("qualified");
    assert!(compare(&qualified, &samples()).is_err());
    let mut unchecked = receipt();
    unchecked["verified"] = json!(false);
    assert!(compare(&unchecked, &samples()).is_err());
    let mut bad = receipt();
    bad["capacity"]["rows"].as_array_mut().unwrap().pop();
    assert!(compare(&bad, &samples()).is_err());
    let mut bad_sample = samples();
    bad_sample[0].peak_ns = bad_sample[0].cut_ns + 1;
    assert!(compare(&receipt(), &bad_sample).is_err());
}

#[test]
fn trigger_is_not_selector_entry_and_peak_is_not_cumulative() {
    let mut s = samples();
    for t in &mut s {
        t.first_ns = 10_000_000;
        t.cut_ns = 8_000_000;
        t.peak_ns = 5_797_101;
        t.selector_ns = 9_000_000;
        t.settle_ns = 9_500_000;
    }
    let prior = receipt();
    let out = compare(&prior, &s).unwrap();
    let cell = &anchor(&out)["pinned"];
    assert_eq!(cell["first_response_fit"], false);
    assert_eq!(cell["cut_fit"], true);
    assert_eq!(cell["step_ns"], 11_594_202);
    for t in &mut s {
        t.peak_ns += 1;
    }
    assert_eq!(
        anchor(&compare(&prior, &s).unwrap())["pinned"]["cut_fit"],
        false
    );
    let mut damaged = prior;
    anchor_mut(&mut damaged)["pool"]
        .as_object_mut()
        .unwrap()
        .remove("resources_fit");
    assert!(compare(&damaged, &s).is_err());
}

#[test]
fn full_group_deadline_edges() {
    let mut fits = receipt();
    anchor_mut(&mut fits)["pool"]["baseline"]["H_900"] = json!(971);
    let out = compare(&fits, &samples()).unwrap();
    let row = anchor(&out);
    assert_eq!(row["held"]["m_900"], 64);
    assert_eq!(row["held"]["min_useful"], 64);
    assert_eq!(row["held"]["extra_bps"], 0);
    assert_eq!(row["held"]["residual_bps"], 17_920_010);
    assert_eq!(row["held"]["fit"], true);

    let mut fails = receipt();
    anchor_mut(&mut fails)["pool"]["baseline"]["H_900"] = json!(970);
    let out = compare(&fails, &samples()).unwrap();
    let row = anchor(&out);
    assert_eq!(row["held"]["m_900"], 65);
    assert_eq!(row["held"]["min_useful"], 65);
    assert_eq!(row["held"]["extra_bps"], Value::Null);
    assert_eq!(row["held"]["residual_bps"], Value::Null);
    assert_eq!(row["held"]["fit"], false);
}

#[test]
fn traffic_and_split_marker_charge() {
    let mut prior = receipt();
    anchor_mut(&mut prior)["free_after_bps"] = json!(861_119);
    let out = compare(&prior, &samples()).unwrap();
    let row = anchor(&out);
    assert_eq!(row["held"]["traffic_threshold"], Value::Null);
    assert_eq!(row["held"]["fit"], false);
    assert_eq!(row["pinned"]["fit"], false);
    assert_eq!(row["wave"]["traffic_threshold"], 64);
    assert_eq!(row["wave"]["min_useful"], 64);
    assert_eq!(row["wave"]["extra_bps"], 0);
    assert_eq!(row["wave"]["residual_bps"], 861_119);
    assert_eq!(row["wave"]["fit"], true);

    let mut exact = receipt();
    anchor_mut(&mut exact)["free_after_bps"] = json!(861_120);
    let out = compare(&exact, &samples()).unwrap();
    let row = anchor(&out);
    assert_eq!(row["held"]["traffic_threshold"], 64);
    assert_eq!(row["held"]["residual_bps"], 0);
    assert_eq!(row["held"]["max_full_role_retries_per_million_useful"], 0);
    assert_eq!(row["held"]["fit"], true);
}

#[test]
fn one_stalled_slot_capacity_changes_split_and_wave() {
    let mut slow = samples();
    for s in &mut slow {
        s.settle_ns = 600_000_000;
        s.packed_ns = 612_000_000;
    }
    let out = compare(&receipt(), &slow).unwrap();
    let row = anchor(&out);
    assert_eq!(row["held"]["live_pair_capacity"], 7);
    assert_eq!(row["pinned"]["live_pair_capacity"], 7);
    assert_eq!(row["wave"]["live_pair_capacity"], 14);
    assert_eq!(row["held"]["step_ns"], 87_428_572);
    assert_eq!(row["wave"]["step_ns"], 43_714_286);
    assert_eq!(row["held"]["H_900"], 128);
    assert_eq!(row["pinned"]["H_900"], 128);
    assert_eq!(row["wave"]["H_900"], 257);
}

#[test]
fn overflow_is_rejected_without_panic() {
    let mut prior = receipt();
    let row = anchor_mut(&mut prior);
    row["q"] = json!(u64::MAX);
    row["guarded_pack_bytes"] = json!(u64::MAX);
    assert!(compare(&prior, &samples()).is_err());
}

#[test]
fn barrier_implementable_and_ideal_differ() {
    let mut prior = receipt();
    anchor_mut(&mut prior)["prep_ns"] = json!(72_600_000);
    let out = compare(&prior, &samples()).unwrap();
    let barrier = &anchor(&out)["wave"]["barrier"];
    let imp = &barrier["serial_drain"];
    let pipelined = &barrier["pipelined_drain"];
    assert_eq!(pipelined["cycle_ns"], 108_600_000);
    assert_eq!(pipelined["fit"], true);
    let ideal = &barrier["ideal_hypothetical"];
    assert_eq!(imp["cycle_ns"], 138_600_000);
    assert_eq!(ideal["cycle_ns"], 75_600_000);
    assert_eq!(imp["H_900"], 891);
    assert_eq!(imp["H_week"], 599_995);
    assert_eq!(ideal["H_900"], 1001);
    assert_eq!(ideal["H_week"], 677_864);
    assert_eq!(imp["fit"], false);
    assert_eq!(ideal["fit"], true);
    assert!(ideal["H_900"].as_u64() > imp["H_900"].as_u64());
}
