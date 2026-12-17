//! Hand-calculated scale sensitivity: binds, relief, parity coverage and MBR.
use super::*;

fn class() -> Value {
    json!({
        "cases":4,
        "link_bps":20,
        "worst":{
            "sample_bytes":53,
            "donor_bytes":10,
            "written_bytes":5,
            "target_read_bytes":5
        }
    })
}

fn fixture() -> (Value, Value) {
    let priced = json!({"priority_bps":135,"with_split_bps":235});
    let v = json!({
        "lanes":4,
        "mode":"range",
        "pricing":{
            "budget":{
                "history_bytes":100,
                "repair_seconds":5,
                "audit_seconds":10,
                "usable_shared_150_bps":1200,
                "quarter_link_150_bps":30
            },
            "foreground":{"sum_bps":10,"point_bps":3,"audit_replay_bps":5},
            "group_bytes":10,
            "container":{
                "bind_bytes":2,
                "survey_bytes":7,
                "quiet_bytes":18,
                "handback_bytes":40,
                "split_at_growth_bps":100,
                "single":priced.clone(),
                "pair":priced.clone(),
                "group":{"priority_bps":165,"with_split_bps":265}
            },
            "retained":{"route_bytes":1,"witness_bytes":3},
            "single":class(),
            "pair":class(),
            "group":{"cases":4,"link_bps":20,"worst":{"sample_bytes":68,
                "target_read_bytes":0,"written_bytes":10,"donor_bytes":20}}
        }
    });
    let prior = json!({"pricing":{
        "evidence":{"arm":{"logical_bytes":10}},
        "control":{"catalog_bytes_per_sweep":3},
        "budget":{"growth_payload_bps":20}
    }});
    (v, prior)
}

fn single(out: &Value) -> &Value {
    out["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["class"] == "single")
        .unwrap()
}

fn group(out: &Value) -> &Value {
    out["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["class"] == "group")
        .unwrap()
}

#[test]
fn amortise_only_the_two_binds_and_keep_the_one_binding_screen() {
    let (v, prior) = fixture();
    let out = assess(&v, &prior).unwrap();
    assert_eq!(out["samples_per_binding_set"], json!([1, 2, 8, 32]));
    let row = single(&out)["grouping"].as_array().unwrap();
    assert_eq!(row.len(), 4);
    let opens: Vec<u64> = row
        .iter()
        .map(|r| r["open_bytes_per_sample"].as_u64().unwrap())
        .collect();
    assert_eq!(opens, [4, 2, 1, 1]);
    assert_eq!(row[0]["shared_bps"], 135);
    assert_eq!(row[0]["with_conversion_bps"], 235);
    assert_eq!(row[0]["binds_per_binding"], 2);
    let costs = single(&out);
    assert_eq!(costs["two_binds_bps"], 8);
    assert_eq!(costs["catalog_and_walk_bps"], 28);
    assert_eq!(costs["body_bps"], 70);
    assert_eq!(costs["survey_bps"], 14);
    let repairs: Vec<u64> = row
        .iter()
        .map(|r| r["repair_phase_bps"].as_u64().unwrap())
        .collect();
    assert_eq!(repairs, [120, 116, 114, 114]);
    let splits: Vec<u64> = row
        .iter()
        .map(|r| r["with_conversion_bps"].as_u64().unwrap())
        .collect();
    assert_eq!(splits, [235, 231, 231, 231]);
    assert!(splits.windows(2).all(|w| w[1] <= w[0]));
    assert!(row.iter().all(|r| r["fits_split"] == true));
}

#[test]
fn screens_never_tighten_when_bindings_are_shared() {
    let (mut v, prior) = fixture();
    v["pricing"]["budget"]["usable_shared_150_bps"] = json!(231);
    let out = assess(&v, &prior).unwrap();
    let row = single(&out)["grouping"].as_array().unwrap();
    assert_eq!(row[0]["split_gap_bps"], 4);
    assert_eq!(row[1]["split_gap_bps"], 0);
    let fits: Vec<bool> = row
        .iter()
        .map(|r| r["fits_split"].as_bool().unwrap())
        .collect();
    assert_eq!(fits, [false, true, true, true]);
    assert!(fits.windows(2).all(|w| !w[0] || w[1]));
}

#[test]
fn handback_becomes_the_phase_max_without_changing_its_volume() {
    let (v, prior) = fixture();
    let out = assess(&v, &prior).unwrap();
    let row = single(&out)["grouping"].as_array().unwrap();
    let returns: Vec<u64> = row
        .iter()
        .map(|r| r["return_phase_bps"].as_u64().unwrap())
        .collect();
    assert_eq!(returns, [116, 116, 116, 116]);
    let phases: Vec<u64> = row
        .iter()
        .map(|r| r["phase_bps"].as_u64().unwrap())
        .collect();
    assert_eq!(phases, [120, 116, 116, 116]);
    let switched: Vec<bool> = row
        .iter()
        .map(|r| r["phase_is_return"].as_bool().unwrap())
        .collect();
    assert_eq!(switched, [false, false, true, true]);
    assert!(phases.windows(2).all(|w| w[1] <= w[0]));
}

#[test]
fn relief_keeps_one_and_shared_bindings_separate_and_never_compounds() {
    let (v, prior) = fixture();
    let out = assess(&v, &prior).unwrap();
    let relief = &single(&out)["relief"];
    assert_eq!(relief["independent_scenarios"], true);
    assert_eq!(relief["handback_charged_once_per_scenario"], true);
    let one = &relief["one_binding"];
    let shared = &relief["shared_binding"];
    assert_eq!(one["samples_per_binding"], 1);
    assert_eq!(shared["samples_per_binding"], 32);
    assert_eq!(one["return_phase_bps"], 116);
    assert_eq!(shared["return_phase_bps"], 116);
    assert_eq!(one["with_conversion_bps"], 228);
    assert_eq!(shared["with_conversion_bps"], 228);
    // The return window rules both phases, so only the freed point work shows.
    assert_eq!(one["relief_vs_own_baseline_bps"], 7);
    assert_eq!(shared["relief_vs_own_baseline_bps"], 3);
    assert_eq!(one["fits"], true);

    let (mut v, prior) = fixture();
    v["pricing"]["container"]["handback_bytes"] = json!(4);
    v["pricing"]["container"]["quiet_bytes"] = json!(8);
    let out = assess(&v, &prior).unwrap();
    let one = &single(&out)["relief"]["one_binding"];
    let shared = &single(&out)["relief"]["shared_binding"];
    assert_eq!(one["return_phase_bps"], 24);
    assert_eq!(shared["return_phase_bps"], 24);
    assert_eq!(one["with_conversion_bps"], 212);
    assert_eq!(shared["with_conversion_bps"], 206);
    // Freed work is measured against each scenario's own row, never added together.
    assert_eq!(one["relief_vs_own_baseline_bps"], 23);
    assert_eq!(shared["relief_vs_own_baseline_bps"], 23);
    assert_eq!(one["repair_phase_bps"], 100);
    assert_eq!(shared["repair_phase_bps"], 94);
}

#[test]
fn relief_distinguishes_shared_only_from_link_failure_and_preserves_the_gate() {
    let (mut v, prior) = fixture();
    v["pricing"]["budget"]["usable_shared_150_bps"] = json!(210);
    let out = assess(&v, &prior).unwrap();
    let one = &single(&out)["relief"]["one_binding"];
    assert_eq!(one["with_conversion_bps"], 228);
    assert_eq!(one["shared_fits"], false);
    assert_eq!(one["shared_only_failure"], true);
    assert_eq!(one["link_failure"], false);
    assert_eq!(one["fits"], false);

    let (mut v, prior) = fixture();
    v["pricing"]["single"]["link_bps"] = json!(31);
    let out = assess(&v, &prior).unwrap();
    let one = &single(&out)["relief"]["one_binding"];
    assert_eq!(one["shared_fits"], true);
    assert_eq!(one["shared_only_failure"], false);
    assert_eq!(one["link_failure"], true);
    assert_eq!(one["link_gap_bps"], 1);
    assert_eq!(one["fits"], false);
}

#[test]
fn fifth_parity_coverage_is_necessary_only_on_a_whole_group_fault() {
    let (mut v, prior) = fixture();
    v["pricing"]["budget"]["quarter_link_150_bps"] = json!(4);
    let out = assess(&v, &prior).unwrap();
    assert!(single(&out)["fifth_half_share"].is_null());
    assert!(single(&out)["mbr_sensitivity"].is_null());
    let half = &group(&out)["fifth_half_share"];
    assert_eq!(half["model"], "whole_group_only");
    assert_eq!(half["group_bytes"], 10);
    assert_eq!(half["encoded_source_bytes"], 20);
    assert_eq!(half["fifth_half_share_bytes"], 10);
    assert_eq!(half["helper_bps"], 20);
    assert_eq!(half["quarter_path_cap_bps"], 4);
    assert_eq!(half["four_path_capacity_bps"], 16);
    assert_eq!(half["peak_link_bps"], 20);
    assert_eq!(half["even"]["coverage_ppm"], 200000);
    assert_eq!(half["even"]["reserve_of_4h_ppm"], 50000);
    assert_eq!(half["even"]["reserve_storage_bytes"], 2);
    assert_eq!(half["even"]["full_copy_over_fraction_ppm"], 100000);
    assert_eq!(half["even"]["full_copy_over_fraction_bytes"], 4);
    assert_eq!(half["uniform"]["coverage_ppm"], 800000);
    assert_eq!(half["uniform"]["reserve_of_4h_ppm"], 200000);
    assert_eq!(half["uniform"]["reserve_storage_bytes"], 8);
    assert_eq!(half["uniform"]["full_copy_over_fraction_ppm"], 400000);
    assert_eq!(half["uniform"]["full_copy_over_fraction_bytes"], 16);
    assert_eq!(half["assumes_independent_fifth_path"], true);
    assert_eq!(half["requires_distinct_parity_with_either_helper"], true);
    assert_eq!(half["failed_fifth_not_covered"], true);
    assert_eq!(half["necessary_only"], true);
    assert_eq!(half["no_bottleneck_credit"], true);
}

#[test]
fn coverage_ppm_rounds_up_and_every_path_shape_uses_the_same_quarter() {
    assert_eq!(coverage_ppm(4, 4).unwrap(), 0);
    assert_eq!(coverage_ppm(20, 30).unwrap(), 0);
    assert_eq!(coverage_ppm(20, 16).unwrap(), 200000);
    assert_eq!(coverage_ppm(7, 4).unwrap(), 428572);
    assert_eq!(coverage_ppm(5, 4).unwrap(), 200000);
    let even = coverage_json(10, 428572).unwrap();
    assert_eq!(even["reserve_of_4h_ppm"], 107143);
    assert_eq!(even["reserve_storage_bytes"], 5);
    assert_eq!(even["full_copy_over_fraction_ppm"], 214286);
    assert_eq!(even["full_copy_over_fraction_bytes"], 9);
}

#[test]
fn mbr_models_whole_group_helper_and_ideal_peak_only() {
    let (v, prior) = fixture();
    let out = assess(&v, &prior).unwrap();
    assert!(single(&out)["mbr_sensitivity"].is_null());
    assert!(single(&out)["fifth_half_share"].is_null());
    let mbr = &group(&out)["mbr_sensitivity"];
    assert_eq!(mbr["model"], "whole_group_only");
    assert_eq!(mbr["helper_bps"], 20);
    assert_eq!(mbr["mbr_helper_bps"], 14);
    assert_eq!(mbr["ideal_peak_per_path_bps"], 4);
    assert_eq!(mbr["ideal_link_fits"], true);
    assert_eq!(mbr["baseline_storage_bytes"], 40);
    assert_eq!(mbr["mbr_storage_bytes"], 54);
    assert_eq!(mbr["extra_storage_bytes"], 14);
    assert_eq!(mbr["extra_storage_at_growth_bps"], 28);
    assert_eq!(mbr["non_amortised_storage"], true);
    assert!(mbr.get("fits_split").is_none());
    assert!(mbr.get("shared_with_helpers_bps").is_none());

    let (mut v, prior) = fixture();
    v["pricing"]["budget"]["quarter_link_150_bps"] = json!(3);
    let out = assess(&v, &prior).unwrap();
    let mbr = &group(&out)["mbr_sensitivity"];
    assert_eq!(mbr["ideal_peak_per_path_bps"], 4);
    assert_eq!(mbr["ideal_link_fits"], false);
}

#[test]
fn refuse_a_broken_decomposition_overflow_and_a_changed_control() {
    let (mut v, prior) = fixture();
    v["pricing"]["single"]["worst"]["sample_bytes"] = json!(17);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    v["pricing"]["single"]["worst"]["donor_bytes"] = json!(9);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    v["pricing"]["single"]["worst"]["target_read_bytes"] = json!(0);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    v["pricing"]["foreground"]["point_bps"] = json!(16);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    v["pricing"]["budget"]["history_bytes"] = json!(u64::MAX);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    let huge = 1u64 << 63;
    v["pricing"]["group_bytes"] = json!(huge);
    v["pricing"]["group"]["worst"]["sample_bytes"] = json!(53);
    v["pricing"]["group"]["worst"]["target_read_bytes"] = json!(huge - 1);
    v["pricing"]["group"]["worst"]["written_bytes"] = json!(1);
    v["pricing"]["group"]["worst"]["donor_bytes"] = json!(2);
    v["pricing"]["container"]["group"]["priority_bps"] = json!(135);
    v["pricing"]["container"]["group"]["with_split_bps"] = json!(235);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    v["pricing"]["container"]["single"]["priority_bps"] = json!(136);
    assert!(assess(&v, &prior).is_err());

    let (mut v, prior) = fixture();
    v["pricing"]["single"] = Value::Null;
    v["pricing"]["pair"] = Value::Null;
    v["pricing"]["group"] = Value::Null;
    assert!(assess(&v, &prior).is_err());
}
