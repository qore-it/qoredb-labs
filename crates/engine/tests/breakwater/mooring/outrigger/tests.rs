use super::verdict::assess;
use super::{POLICIES, arm, mode};
use serde_json::{Value, json};

fn base_row(i: usize) -> Value {
    let policy = POLICIES[i];
    let overlap = policy == "Overlap";
    let serial = policy == "Serial";
    let deferred = policy == "Deferred";
    let completion = if overlap {
        50_000_000_000u64
    } else if serial {
        70_000_000_000u64
    } else if deferred {
        120_000_000_000u64
    } else {
        55_000_000_000u64
    };
    let flow = if overlap {
        json!({
            "peak_unconfirmed":128u64 << 20,"overlapped_steps":399,
            "wait_ns":2_000_000u64,"drain_ns":1_000_000u64,
            "steps":400,"step_ns":10_000_000u64,"max_step_ns":1_000_000u64,
            "final_ns":10_000_000u64
        })
    } else {
        json!({
            "peak_unconfirmed":0,"overlapped_steps":0,
            "wait_ns":0,"drain_ns":0,"steps":if serial {400}else{0},
            "step_ns":0,"max_step_ns":0,
            "final_ns":if policy == "End" {20_000_000u64}else{10_000_000u64}
        })
    };
    json!({
        "policy":policy,"lane":"Separate","variant":"Pair",
        "busy":super::BUSY[i],"mode":mode(policy),
        "coverage":true,"low_entry":true,"foreground_met":true,
        "combined_met":!deferred && !serial,
        "headroom_met":!deferred && !serial,
        "reserve_with_audit":!deferred && !serial,
        "max_callers":8,"service_ns":40_000_000_000u64,
        "completion_ns":completion,
        "notify_ns":1_000_000u64,
        "sync_stalls":if overlap {0}else{1},
        "stalls128":if overlap {0}else{1},
        "audit":{
            "audit_met":true,"end_debt":0,"peak_lag":64,
            "max_age_ns":1_000_000u64,"occupancy_ns":40_000_000_000u64
        },
        "flow":flow
    })
}

fn panel() -> Vec<Value> {
    (0..16).map(base_row).collect()
}

fn index(block: usize, policy: &str) -> usize {
    arm(block, policy)
}

#[test]
fn complete_valid_panel_can_earn_an_operating_win() {
    let rows = panel();
    // Serial misses the 60 s operating gate; that miss must stay visible
    // but must not erase a valid Overlap-before-Serial comparison.
    let serial = &rows[index(0, "Serial")];
    assert_eq!(serial["combined_met"], false);
    assert!(serial["completion_ns"].as_u64().unwrap() > 60_000_000_000);
    assert_eq!(serial["flow"]["steps"], 400);
    let report = assess(&rows);
    assert_eq!(report["complete"], true);
    assert_eq!(report["all_coverage"], true);
    assert_eq!(report["all_low_entry"], true);
    assert_eq!(report["all_host"], true);
    assert_eq!(report["all_foreground"], true);
    assert_eq!(report["all_flow"], true);
    assert_eq!(report["all_overlap_gates"], true);
    assert_eq!(report["admitted_pairs"], 4);
    assert_eq!(report["pair_wins"], 4);
    assert_eq!(report["all_before_serial"], true);
    assert_eq!(report["all_deadline"], true);
    assert_eq!(report["ceiling_met"], true);
    assert_eq!(report["later_writes"], true);
    assert_eq!(report["final_comparisons_valid"], true);
    assert_eq!(report["all_final_not_longer"], true);
    assert_eq!(report["all_sync_stalls_not_higher"], true);
    assert_eq!(report["all_stalls128_not_higher"], true);
    assert_eq!(report["operating_win"], true);
    assert_eq!(report["transfer_prediction"], true);
    let first = &report["pairs"][0];
    assert_eq!(first["overlap_before_serial"], true);
    assert_eq!(first["overlap_final_ns"], 10_000_000);
    assert_eq!(first["end_final_ns"], 20_000_000);
    assert_eq!(first["final_delta_ns"], -10_000_000);
    assert_eq!(first["final_not_longer"], true);
    assert_eq!(first["sync_stalls_not_higher"], true);
    let mut slower = rows;
    slower[index(0, "Overlap")]["flow"]["final_ns"] = json!(30_000_000u64);
    slower[index(0, "Overlap")]["sync_stalls"] = json!(3);
    let report = assess(&slower);
    assert_eq!(report["pairs"][0]["final_delta_ns"], 10_000_000);
    assert_eq!(report["pairs"][0]["final_not_longer"], false);
    assert_eq!(report["pairs"][0]["sync_stalls_not_higher"], false);
    assert_eq!(report["all_final_not_longer"], false);
    assert_eq!(report["final_comparisons_valid"], true);
}

#[test]
fn incomplete_rows_or_missing_metrics_cannot_win() {
    let mut short = panel();
    short.pop();
    let report = assess(&short);
    assert_eq!(report["complete"], false);
    assert_eq!(report["operating_win"], false);
    assert_eq!(report["pairs"], json!([]));

    let mut rows = panel();
    let overlap = index(0, "Overlap");
    rows[overlap]["flow"]
        .as_object_mut()
        .unwrap()
        .remove("peak_unconfirmed");
    let report = assess(&rows);
    assert_eq!(report["all_flow"], false);
    assert_eq!(report["admitted_pairs"], 3);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    let deferred = index(0, "Deferred");
    rows[deferred].as_object_mut().unwrap().remove("flow");
    assert_eq!(assess(&rows)["all_flow"], false);
    assert_eq!(assess(&rows)["operating_win"], false);

    let mut rows = panel();
    let serial = index(0, "Serial");
    rows[serial]
        .as_object_mut()
        .unwrap()
        .remove("completion_ns");
    let report = assess(&rows);
    assert_eq!(report["pairs"][0]["overlap_before_serial"], false);
    assert_eq!(report["admitted_pairs"], 3);
    assert_eq!(report["operating_win"], false);
}

#[test]
fn invalid_host_or_audit_evidence_withholds_the_win() {
    for key in ["coverage", "low_entry"] {
        let mut rows = panel();
        rows[index(3, "Deferred")][key] = json!(false);
        let report = assess(&rows);
        assert_eq!(report["all_host"], false);
        assert_eq!(report["operating_win"], false);
    }
    let mut rows = panel();
    rows[index(0, "Overlap")]["audit"]["end_debt"] = json!(9);
    let report = assess(&rows);
    assert_eq!(report["all_overlap_gates"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(1, "Overlap")]["audit"]
        .as_object_mut()
        .unwrap()
        .remove("max_age_ns");
    let report = assess(&rows);
    assert_eq!(report["all_overlap_gates"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(2, "Serial")]["foreground_met"] = json!(false);
    let report = assess(&rows);
    assert_eq!(report["admitted_pairs"], 3);
    assert_eq!(report["raw_before_serial"], 4);
    assert_eq!(report["transfer_prediction"], true);
    assert_eq!(report["operating_win"], false);
}

#[test]
fn swapped_host_conditions_and_duplicate_arms_are_rejected() {
    let mut rows = panel();
    rows.swap(2, 5);
    assert_eq!(assess(&rows)["complete"], false);
    let mut rows = panel();
    rows[2] = rows[3].clone();
    assert_eq!(assess(&rows)["transfer_prediction"], false);
}

#[test]
fn overlap_gates_need_ceiling_later_writes_and_normal_service() {
    let mut rows = panel();
    rows[index(0, "Overlap")]["flow"]["peak_unconfirmed"] = json!((128u64 << 20) + 1);
    let report = assess(&rows);
    assert_eq!(report["ceiling_met"], false);
    assert_eq!(report["all_overlap_gates"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(1, "Overlap")]["flow"]["overlapped_steps"] = json!(0);
    let report = assess(&rows);
    assert_eq!(report["later_writes"], false);
    assert_eq!(report["all_overlap_gates"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "Overlap")]["max_callers"] = json!(9);
    assert_eq!(assess(&rows)["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "Overlap")]["service_ns"] = json!(58_982_400_001u64);
    assert_eq!(assess(&rows)["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "Overlap")]["combined_met"] = json!(false);
    assert_eq!(assess(&rows)["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "Overlap")]["headroom_met"] = json!(false);
    assert_eq!(assess(&rows)["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "Overlap")]["reserve_with_audit"] = json!(false);
    assert_eq!(assess(&rows)["operating_win"], false);
}

#[test]
fn a_missed_or_slower_overlap_or_missing_end_evidence_cannot_win() {
    let mut rows = panel();
    rows[index(0, "Overlap")]["completion_ns"] = json!(60_000_000_001u64);
    let report = assess(&rows);
    assert_eq!(report["all_deadline"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "Overlap")]["completion_ns"] = json!(70_000_000_000u64);
    let report = assess(&rows);
    assert_eq!(report["all_before_serial"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(2, "End")]["audit"]["audit_met"] = json!(false);
    let report = assess(&rows);
    assert_eq!(report["final_comparisons_valid"], false);
    assert_eq!(report["operating_win"], false);

    let mut rows = panel();
    rows[index(0, "End")]["flow"]
        .as_object_mut()
        .unwrap()
        .remove("final_ns");
    let report = assess(&rows);
    assert_eq!(report["final_comparisons_valid"], false);
    assert_eq!(report["operating_win"], false);
}
