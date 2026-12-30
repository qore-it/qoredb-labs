//! One-hop singleton pilot information counting. Synthetic necessary bound only.

#[path = "folio_pilot/finite.rs"]
mod finite;
#[path = "folio_pilot/model.rs"]
mod model;
#[path = "folio_pilot/report.rs"]
mod report;

use qoredb_goals::canonical::sha256_hex;
use serde_json::Value;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/folio-protocol.md");

#[test]
fn folio_pilot_information_counting() {
    let finite = finite::run_finite_checks();
    let (table_cases, collision_ok) = finite::table_checks();
    assert!(table_cases > 0);
    assert!(collision_ok, "union bound must leave >1/2 distinct chance");
    let protocol_sha256 = sha256_hex(PROTOCOL);
    let value = report::build(&protocol_sha256, &finite, table_cases);
    assert_eq!(
        value["schema"].as_str(),
        Some("qoredb-goals/folio-pilots/v1")
    );
    assert_eq!(
        value["protocol_sha256"].as_str(),
        Some(protocol_sha256.as_str())
    );
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["conditioning"]["union_collision_below_half"], true);
    assert_eq!(value["finite"]["table_cases"].as_u64(), Some(table_cases));
    assert_eq!(value["finite"]["exact_corner_cases"].as_u64(), Some(24));
    assert!(value["finite"]["enumerated_matches"].as_u64().unwrap() > 0);
    assert_eq!(value["cases"].as_array().unwrap().len(), 10);
    assert_eq!(value["whole_chain"]["more_than_six_fits_singleton"], false);
    let cases = value["cases"].as_array().unwrap();
    for pb in [2_u64, 10] {
        let rows: Vec<&Value> = cases
            .iter()
            .filter(|row| row["pb"].as_u64() == Some(pb))
            .collect();
        assert_eq!(rows.len(), 5);
        for pair in rows.windows(2) {
            assert!(
                pair[0]["combined_lower_bits"].as_u64().unwrap()
                    > pair[1]["combined_lower_bits"].as_u64().unwrap()
            );
        }
        for row in rows {
            let full = row["occupancy_percent"].as_u64() == Some(100);
            let expected_slack = match pb {
                2 => 4,
                10 => 2,
                _ => unreachable!(),
            };
            assert_eq!(
                row["P"]["exact_corner"].as_bool(),
                Some(false),
                "P count is not exact b-capacity"
            );
            if full {
                assert_eq!(row["P"]["slack"].as_u64(), Some(expected_slack));
            } else {
                assert!(row["P"]["slack"].as_u64().unwrap() > 0);
                assert!(row["R"]["slack"].as_u64().unwrap() > 0);
            }
            assert_eq!(
                row["R"]["exact_corner"].as_bool(),
                Some(full),
                "R is exact corner only at full occupancy"
            );
            let budget = row["budget"].as_array().unwrap();
            assert_eq!(budget.len(), 2);
            let one = &budget[0];
            let four = &budget[1];
            assert_eq!(one["copies"].as_u64(), Some(1));
            assert_eq!(four["copies"].as_u64(), Some(4));
            assert_eq!(one["exceeds_whole_budget"].as_bool(), Some(false));
            assert_eq!(
                four["exceeds_whole_budget"].as_bool(),
                Some(pb == 10 && row["occupancy_percent"].as_u64().unwrap() != 75),
                "4-copy exclusion pattern"
            );
        }
    }
    let full2 = cases
        .iter()
        .find(|row| row["pb"].as_u64() == Some(2) && row["occupancy_percent"].as_u64() == Some(100))
        .unwrap();
    let gb = |row: &Value| row["combined_lower_bytes"].as_u64().unwrap() / model::GB_BYTES;
    assert_eq!(gb(full2), 362);
    let full10 = cases
        .iter()
        .find(|row| {
            row["pb"].as_u64() == Some(10) && row["occupancy_percent"].as_u64() == Some(100)
        })
        .unwrap();
    assert_eq!(gb(full10), 1819);
    assert_eq!(
        full10["budget"][0]["exceeds_whole_budget"].as_bool(),
        Some(false)
    );
    assert_eq!(
        full10["budget"][1]["exceeds_whole_budget"].as_bool(),
        Some(true)
    );
    let p10_75 = cases
        .iter()
        .find(|row| row["pb"].as_u64() == Some(10) && row["occupancy_percent"].as_u64() == Some(75))
        .unwrap();
    assert_eq!(gb(p10_75), 488);
    assert_eq!(
        p10_75["budget"][1]["exceeds_whole_budget"].as_bool(),
        Some(false)
    );
    let p10_90 = cases
        .iter()
        .find(|row| row["pb"].as_u64() == Some(10) && row["occupancy_percent"].as_u64() == Some(90))
        .unwrap();
    assert_eq!(
        p10_90["budget"][1]["exceeds_whole_budget"].as_bool(),
        Some(true)
    );
    let line = serde_json::to_string(&value).expect("compact folio pilots report");
    println!("\nQOREDB_FOLIO_PILOTS {line}");
}

#[test]
fn finite_cases_and_adjacent_counts() {
    let finite = finite::run_finite_checks();
    assert_eq!(finite.exact_corner_cases, 24);
    assert_eq!(finite.infeasible_above_capacity, 24);
    assert_eq!(finite.infeasible_preceding_pages, 24);
    assert!(finite.enumerated_matches > 0);
    assert!(finite.smoothing_universe_cases > 0);
    assert!(finite.smoothing_unbalanced_strict > 0);
    assert!(finite.binomial_central_cases > 0);
    let (cases, collision_ok) = finite::table_checks();
    assert_eq!(cases, 10);
    assert!(collision_ok);
}
