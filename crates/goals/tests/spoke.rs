//! Graph bounds and exact custody/repair checks for the spoke protocol.

#![recursion_limit = "512"]

#[path = "spoke/brute.rs"]
mod brute;
#[path = "spoke/bytes.rs"]
mod bytes;
#[path = "spoke/gf16.rs"]
mod gf16;
#[path = "spoke/layout.rs"]
mod layout;
#[path = "spoke/model.rs"]
mod model;
#[path = "spoke/report.rs"]
mod report;

use qoredb_goals::canonical::sha256_hex;
use serde_json::Value;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/spoke-protocol.md");
const PROTOCOL_SHA: &str = "837e50b4211c15a7a54e8231e4e24bf3bfb23c0ab19baebed8079ff6c4969f00";

fn u(value: &Value) -> u64 {
    value.as_u64().expect("integer field")
}
fn s(value: &Value) -> &str {
    value.as_str().expect("string field")
}

#[test]
fn affine_rotations_are_pair_transitive() {
    assert_eq!(sha256_hex(PROTOCOL), PROTOCOL_SHA);
    let stats = gf16::validate_rotations(&gf16::affine_rotations());
    assert!(stats.all_permutations && stats.distinct && stats.pair_images_all_distinct);
    assert_eq!(
        (stats.rotations, stats.base_ordered_pairs_checked),
        (240, 240)
    );
}

#[test]
fn deterministic_spoke_report() {
    assert_eq!(sha256_hex(PROTOCOL), PROTOCOL_SHA);
    let value = report::build(PROTOCOL_SHA);
    assert_eq!(s(&value["schema"]), "qoredb-goals/spoke/v1");
    assert_eq!(s(&value["marker"]), "QOREDB_SPOKE");
    assert_eq!(s(&value["protocol_sha256"]), PROTOCOL_SHA);
    assert_eq!(value["synthetic"], true);
    for flag in [
        "hardware_timing",
        "qualification_evidence",
        "promotion",
        "deployment_authorized",
    ] {
        assert_eq!(value[flag], false);
    }
    let stars = value["star_series_k2_to_14"].as_array().expect("star rows");
    assert_eq!(stars.len(), 13);
    for (index, row) in stars.iter().enumerate() {
        let k = (index + 2) as u64;
        assert_eq!(u(&row["k"]), k);
        for flag in [
            "storage_per_source_matches",
            "uniform_target_matches",
            "source_reads_matches_expected",
            "rotation_loss_balance_verified",
            "site_storage_balanced",
        ] {
            assert_eq!(row[flag], true);
        }
        assert_eq!(u(&row["rotation_loss_observations"]), 57_600);
        assert_eq!(u(&row["lost_parity_holder_cases"]), 15);
        assert_eq!(u(&row["lost_parity_holder_reads_total"]), 15 * k);
        assert_eq!(
            (
                u(&row["worst_whole_repair_reads"]),
                u(&row["worst_whole_repair_writes"])
            ),
            (k, k)
        );
        assert_eq!(
            (
                u(&row["max_helper_load"]),
                u(&row["worst_single_symbol_degraded_reads"])
            ),
            (1, k)
        );
        assert_eq!(u(&row["direct_symbol_reads"]), 1);
    }
    let triangle = &value["triangle"];
    assert_eq!(
        (
            s(&triangle["storage_per_source"]),
            s(&triangle["uniform_target"]),
            s(&triangle["source_reads"])
        ),
        ("7/3", "7/48", "47/240")
    );
    assert_eq!(triangle["source_reads_matches_expected"], true);
    assert_eq!(
        (
            u(&triangle["worst_whole_repair_writes"]),
            u(&triangle["max_helper_load"])
        ),
        (2, 2)
    );
    assert_eq!(u(&triangle["byte_parity_targets_verified"]), 30);
    let comparison = &value["star_triangle_comparison"];
    assert_eq!(comparison["same_average_source_reads"], true);
    assert_eq!(comparison["same_direct_symbol_reads"], true);
    assert_eq!(
        (
            u(&comparison["star_max_helper_load"]),
            u(&comparison["triangle_max_helper_load"])
        ),
        (1, 2)
    );
    let complete = value["complete_graph_alternatives"]
        .as_array()
        .expect("complete rows");
    assert_eq!(complete.len(), 3);
    for (row, (k, delta)) in complete
        .iter()
        .zip([(6, "1/240"), (10, "1/80"), (15, "1/40")])
    {
        assert_eq!(u(&row["k"]), k);
        assert_eq!(
            (
                row["source_reads_matches_expected"].as_bool(),
                row["source_reads_delta_from_star_bound"].as_str()
            ),
            (Some(false), Some(delta))
        );
    }
    let small = &value["small_graphs"];
    assert_eq!(
        (
            small["all_formula_checks"].as_bool(),
            small["all_lower_bound_checks"].as_bool()
        ),
        (Some(true), Some(true))
    );
    assert!(u(&small["labeled_simple_no_isolated_graphs_checked"]) > 0);
    let raw = &small["raw_access_minima"];
    assert_eq!(
        (
            raw["all_min_reads_match"].as_bool(),
            raw["all_min_max_helper_loads_match"].as_bool()
        ),
        (Some(true), Some(true))
    );
    assert!(u(&raw["lost_parity_holder_pairs_checked"]) > 0);
    let custody = &value["custody"];
    assert_eq!(
        (
            custody["all_zero_differences"].as_bool(),
            custody["padding_bytes"].as_u64()
        ),
        (Some(true), Some(0))
    );
    assert!(u(&custody["exact_byte_targets_verified"]) > 0);
    assert!(u(&custody["parity_target_bytes_verified"]) > 0);
    let neg = &custody["negative_controls"];
    assert_eq!(
        (
            u(&neg["cases"]),
            u(&neg["recovered_with_parity_fallback"]),
            u(&neg["refused_without_output"])
        ),
        (6, 3, 3)
    );
    assert_eq!(u(&neg["outside_contract_third_unavailable_refused"]), 1);
    assert_eq!(u(&value["expected_formulas"]["differences_found"]), 0);
    let line = serde_json::to_string(&value).expect("compact spoke report");
    println!("\nQOREDB_SPOKE {line}");
}
