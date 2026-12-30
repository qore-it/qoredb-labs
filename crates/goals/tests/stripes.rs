//! Striped-window vote model, oracle and hidden-evidence bill.

#[path = "stripes/cost.rs"]
mod cost;
#[path = "stripes/evidence.rs"]
mod evidence;
#[path = "stripes/history.rs"]
mod history;
#[path = "stripes/masks.rs"]
mod masks;
#[path = "stripes/model.rs"]
mod model;
#[path = "stripes/oracle.rs"]
mod oracle;
#[path = "stripes/recovery_study.rs"]
mod recovery_study;
#[path = "stripes/report.rs"]
mod report;
#[path = "stripes/state_oracle.rs"]
mod state_oracle;
#[path = "stripes/study.rs"]
mod study;
#[path = "stripes/window.rs"]
mod window;

use qoredb_goals::canonical::sha256_hex;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/stripes-protocol.md");
const COMMON: &[u8] = include_bytes!("../../../docs/research/second-growth-protocol.md");
const PROTOCOL_SHA: &str = "6a38e2f3aaf64e6aaf79fb47df63eb83d9bf7023e5560e6294bf4884c2ef78fa";
const COMMON_SHA: &str = "fa6a4e85561c25368f373f6b85acf607e7584d69619fe5c727bc6965b6e802d1";

#[test]
fn protocol_pins_match() {
    assert_eq!(sha256_hex(PROTOCOL), PROTOCOL_SHA);
    assert_eq!(sha256_hex(COMMON), COMMON_SHA);
}

#[test]
fn masks_distinguish_fragment_quorum_from_complete_voters() {
    let value = report::masks();
    let widths = value["widths"].as_array().expect("width rows");
    assert_eq!(widths.len(), 3);
    for row in widths {
        assert!(
            row["all_stripe_quorums_fewer_than_two_complete"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(row["pair_union_without_full_site"].as_u64().unwrap() > 0);
    }
    assert_eq!(value["cyclic_three"]["analysis"]["complete_voters"], 0);
    assert_eq!(
        value["cyclic_three"]["analysis"]["all_stripe_quorums"],
        true
    );
    assert_eq!(
        value["cyclic_three"]["analysis"]["union_without_full_site"],
        true
    );
    assert!(value["oracle_full_checks"].as_u64().unwrap() > 0);
    assert!(value["oracle_pair_checks"].as_u64().unwrap() > 0);
}

#[test]
fn real_ordered_outcomes_use_independent_verdict_oracle() {
    let value = report::outcomes();
    assert_eq!(value["cases"], 8);
    assert_eq!(value["oracle_matches"], true);
    assert_eq!(value["verdicts"]["committed"], 5);
    assert_eq!(value["verdicts"]["conflict"], 1);
    assert_eq!(value["verdicts"]["exists"], 1);
    assert_eq!(value["verdicts"]["read_only"], 1);
    assert_eq!(value["retry"]["reused"], true);
    assert_eq!(value["retry"]["changed_intent_rejected"], true);
    assert_eq!(value["omitted_dependency"]["original_checkout"], "conflict");
    assert_eq!(
        value["omitted_dependency"]["without_shipping_range"],
        "committed"
    );
    assert_eq!(value["split"]["missing_piece"], "missing");
    assert_eq!(value["split"]["tampered_piece"], "corrupt");
    assert_eq!(value["split"]["bad_digest_piece"], "corrupt");
    assert_eq!(value["split"]["switched_term_piece"], "corrupt");
    assert_eq!(value["split"]["switched_attempt_piece"], "corrupt");
    assert_eq!(value["split"]["mixed_total_piece"], "corrupt");
    assert_eq!(value["split"]["switched_order_piece"], "corrupt");
    assert_eq!(value["split"]["switched_parent_piece"], "corrupt");
    assert_eq!(value["split"]["invalid_attempt_zero"], "limit");
    assert_eq!(value["policy_change"]["oracle_matches"], true);
}

#[test]
fn recovery_and_partial_application_match_independent_oracle() {
    let value = report::recovery();
    assert_eq!(value["oracle_matches"], true);
    assert_eq!(value["read_gated_after_refusal"], "unavailable_not_absent");
    assert_eq!(
        value["scenarios"]["fragment_quorum_no_full_site"]["application"],
        "refused"
    );
    assert_eq!(
        value["scenarios"]["single_complete_site"]["prior_ack_assumed"],
        false
    );
    assert_eq!(
        value["scenarios"]["lost_state_not_inspected"]["poison_lost_absent"],
        "serve"
    );
    assert_eq!(
        value["scenarios"]["lost_state_not_inspected"]["poison_lost_complete"],
        "readopt"
    );
    assert_eq!(
        value["scenarios"]["wrong_applied_record"]["changed_contents"],
        "refuse_application"
    );
    assert_eq!(
        value["scenarios"]["wrong_selection"]["voters_mask"],
        "refuse_selection"
    );
    assert_eq!(
        value["scenarios"]["pre_application_interruption"]["one_site_applied"],
        "readopt"
    );
    assert_eq!(value["scenarios"]["term"]["future"], "refuse_future");
    assert_eq!(
        value["scenarios"]["unresolved"]["one_plus_eight"],
        "refused_nine"
    );
}

#[test]
fn cost_bill_prices_hidden_evidence_and_equal_lanes() {
    let value = cost::build();
    assert_eq!(
        value["baseline_d077"]["guarded"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["max_startup_ns"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        vec![2_671, 3_870, 5_670, 7_169, 7_919, 8_669]
    );
    assert_eq!(
        value["baseline_d077"]["guarded"]["primary_starts"].as_u64(),
        Some(29_314)
    );
    assert_eq!(
        value["baseline_d077"]["guarded"]["primary_bytes"].as_u64(),
        Some(703_260_672)
    );
    assert_eq!(
        value["baseline_d077"]["reply"]["primary_bytes"].as_u64(),
        Some(754_718_720)
    );
    assert!(
        value["baseline_d077"]["rates_scope"]
            .as_str()
            .unwrap()
            .contains("per participating endpoint")
    );
    assert_eq!(value["hidden_assumptions"]["stripe_receipt_bytes"], 32);
    assert_eq!(value["hidden_assumptions"]["split_identity_bytes"], 256);
    let rows = value["rows"].as_array().expect("cost rows");
    assert_eq!(rows.len(), 32);
    assert!(
        rows.iter()
            .any(|r| r["arm"] == "split_with_selection"
                && r["safe_with_two_complete_voters"] == true)
    );
    assert!(rows.iter().any(
        |r| r["arm"] == "fragment_majority_only" && r["safe_with_two_complete_voters"] == false
    ));
    assert_eq!(value["zero_byte"]["split_with_selection_chain"], 4);
}

#[test]
fn deterministic_stripes_report() {
    let value = report::build(PROTOCOL_SHA, COMMON_SHA);
    assert_eq!(value["schema"], "qoredb-goals/stripes/v1");
    assert_eq!(value["protocol_sha256"], PROTOCOL_SHA);
    assert_eq!(value["common_protocol_sha256"], COMMON_SHA);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["marker"], "QOREDB_STRIPES");
    assert_eq!(value["outcomes"]["cases"], 8);
    assert_eq!(
        value["masks"]["cyclic_three"]["analysis"]["complete_voters"],
        0
    );
    assert_eq!(
        value["cost"]["baseline_d077"]["guarded"]["primary_starts"],
        29_314
    );
    assert!(
        value["cost"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["arm"] == "split_with_selection")
    );
    let line = serde_json::to_string(&value).expect("compact stripes report");
    println!("\nQOREDB_STRIPES {line}");
}
