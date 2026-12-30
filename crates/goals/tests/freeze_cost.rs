//! Synthetic structural cost comparison for freeze placement.
//! No timing, service, promotion or deployment claim.

#[path = "freeze_cost/checks.rs"]
mod checks;
#[path = "freeze_cost/controls.rs"]
mod controls;
#[path = "freeze_cost/model.rs"]
mod model;
#[path = "freeze_cost/report.rs"]
mod report;

const PROTOCOL_BYTES: &[u8] = include_bytes!("../../../docs/research/freeze-protocol.md");

#[test]
fn deterministic_freeze_cost_report() {
    let value = report::build(PROTOCOL_BYTES);
    assert_eq!(
        value["schema"].as_str(),
        Some("qoredb-goals/freeze-cost/v1")
    );
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["protocol_sha256"].as_str().map(str::len), Some(64));
    assert_eq!(value["assumptions"]["no_replay"], true);
    assert_eq!(
        value["assumptions"]["direct_installed_selected_records"],
        true
    );
    assert_eq!(
        value["assumptions"]["credits_future_unconfirmed_installs"],
        false
    );
    assert_eq!(
        value["assumptions"]["base_seed_discard_only_after_refence"],
        true
    );
    assert_eq!(value["workloads"].as_array().expect("workloads").len(), 3);
    assert_eq!(
        value["tile_screens"]
            .as_array()
            .expect("tile screens")
            .len(),
        21
    );
    let rows = value["tile_screens"].as_array().expect("tile screens");
    let over_cap_count = rows
        .iter()
        .filter(|row| {
            row["grants_over_hot_cap_bytes"]
                .as_u64()
                .expect("grant over cap")
                > 0
        })
        .count();
    assert_eq!(over_cap_count, 6);
    for row in rows {
        assert_eq!(
            row["permanent_b_loss"]["seed_plus_repair_bytes_perfect_reuse"],
            35_747_392
        );
    }
    let hot256 = rows
        .iter()
        .find(|row| {
            row["workload"] == "hot_repeated_same_40" && row["tile_size_w"].as_u64() == Some(256)
        })
        .expect("hot W=256 row");
    assert_eq!(hot256["total_seeds"].as_u64(), Some(216));
    assert_eq!(hot256["side_budget"]["first_wait_turn"].as_u64(), Some(1));
    assert_eq!(hot256["side_budget"]["end_debt"].as_u64(), Some(0));
    assert_eq!(
        hot256["base_seed_bytes_discardable_before_refence"].as_u64(),
        Some(0)
    );
    let controls = &value["controls"];
    assert_eq!(
        controls["all_third_prepaid"]["permanent_b_loss_prepaid_plus_repair_bytes"],
        35_747_392
    );
    assert_eq!(
        controls["all_third_prepaid"]["base_seed_bytes_discardable_after_refence_without_another_copy"],
        0
    );
    assert_eq!(
        controls["fixed_ab_blocking"]["suffix_accepted_while_a_offline"],
        false
    );
    assert_eq!(
        controls["fixed_ab_blocking"]["accepted_updates"].as_u64(),
        Some(0)
    );
    assert_eq!(
        controls["fixed_ab_blocking"]["first_wait_turn"].as_u64(),
        Some(1)
    );
    assert_eq!(
        controls["latest_per_target_directory"]["directory_bytes"].as_u64(),
        Some(65_600)
    );
    assert_eq!(
        controls["latest_per_target_directory"]["fits_hot_header"],
        false
    );
    let exception_rows = controls["bounded_exception_triples"]["by_workload"]
        .as_array()
        .expect("exception rows");
    let hot_exceptions = exception_rows
        .iter()
        .find(|row| row["workload"] == "hot_repeated_same_40")
        .expect("hot exception row");
    assert_eq!(hot_exceptions["required_entries"].as_u64(), Some(40));
    assert_eq!(hot_exceptions["first_stall_turn"].as_u64(), Some(0));
    let clustered_exceptions = exception_rows
        .iter()
        .find(|row| row["workload"] == "clustered_consecutive")
        .expect("clustered exception row");
    assert_eq!(clustered_exceptions["first_stall_turn"].as_u64(), Some(21));
    assert_eq!(
        clustered_exceptions["refused_or_deferred_updates"].as_u64(),
        Some(9_400)
    );
    assert_eq!(
        controls["bounded_exception_triples"]["evicts_late_history_on_overwrite"],
        false
    );
    assert_eq!(value["two_pb"]["tiles"].as_u64(), Some(2_496));
    assert_eq!(
        value["two_pb"]["first_cold_group_seed_bytes_worst"].as_u64(),
        Some(32_051_282_040_320)
    );
    assert_eq!(
        value["two_pb"]["side_budget"]["first_wait_turn"].as_u64(),
        Some(1)
    );
    assert_eq!(
        value["boundaries"]["grant_tiles_over_min"].as_u64(),
        Some(2_497)
    );
    let line = serde_json::to_string(&value).expect("compact freeze cost report");
    println!("\nQOREDB_FREEZE_COST {line}");
}

#[test]
fn adjacent_boundary_probes_and_negative_assertions() {
    checks::verify_edges();
}
