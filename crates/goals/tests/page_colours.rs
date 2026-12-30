//! Two-axis selector page routing bound and small real-lookup scans.

#[path = "page_colours/bound.rs"]
mod bound;
#[path = "page_colours/history.rs"]
mod history;
#[path = "page_colours/model.rs"]
mod model;
#[path = "page_colours/report.rs"]
mod report;
#[path = "page_colours/route.rs"]
mod route;

use qoredb_goals::canonical::sha256_hex;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/page-colours-protocol.md");
const PROTOCOL_SHA: &str = "273e2396d50f0290cb943720dd5771383898acd646492c9bc818217842ede9f5";

fn verify_pin() {
    assert_eq!(sha256_hex(PROTOCOL), PROTOCOL_SHA);
}

#[test]
fn bound_is_conservative_integer_floor() {
    assert_eq!(bound::bits_per_key(0, 6), 0);
    assert_eq!(bound::bits_per_key(1, 6), 0);
    assert_eq!(bound::bits_per_key(6, 6), 0);
    assert_eq!(bound::bits_per_key(7, 6), 2);
    assert_eq!(bound::bits_per_key(12, 6), 9);
    assert_eq!(bound::bits_per_key(6, 2), 6);
    assert_eq!(bound::bits_per_key(6, 1), 9);
    assert_eq!(bound::bits_per_key(3, 1), 2);
    assert_eq!(bound::bits_per_key(6, 7), 0);
    assert!(bound::bits_per_key(1536, 6) > 0);
}

#[test]
fn deterministic_page_colours_report() {
    verify_pin();
    let value = report::build(PROTOCOL_SHA);
    assert_eq!(value["schema"], "qoredb-goals/page-colours/v1");
    assert_eq!(value["protocol_sha256"], PROTOCOL_SHA);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["exhaustion"]["permutations"], 720);
    assert_eq!(value["exhaustion"]["groupings"], 15);
    assert_eq!(value["exhaustion"]["answer_pairs"], 8100);
    assert_eq!(value["exhaustion"]["covered_min"], 8);
    assert_eq!(value["exhaustion"]["covered_max"], 8);
    assert_eq!(value["exhaustion"]["required_answer_pairs"], 90);
    assert_eq!(value["exhaustion"]["floor_bits"], 6);
    assert_eq!(value["exhaustion"]["fixed_recording"]["answer_pairs"], 90);
    assert_eq!(value["exhaustion"]["fixed_effective"]["answer_pairs"], 90);
    assert_eq!(
        value["exhaustion"]["offline_regrouping"]["answer_pairs"],
        1350
    );
    assert_eq!(
        value["exhaustion"]["cross_cuts"]["fixed_recording_checks"],
        25_920
    );
    assert_eq!(value["exhaustion"]["cross_cuts"]["offline_checks"], 388_800);
    assert_eq!(value["exhaustion"]["cross_cuts"]["offline_same"], 64_800);
    assert_eq!(value["counterexamples"]["axis_changes_rejected"], 2);
    assert_eq!(value["counterexamples"]["cross_page_pair_covered"], false);
    assert_eq!(
        value["counterexamples"]["seventh_version"]["bits_per_key"],
        2
    );
    assert_eq!(value["history"]["cases"], 3);
    assert_eq!(value["history"]["versions_created"], 17);
    assert_eq!(value["history"]["immutable_parent_checks"], 1);
    assert!(value["history"]["late_tie_lookups"].as_u64().unwrap() > 0);
    assert!(
        value["history"]["resurrecting_older_live_controls"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(value["table"].as_array().unwrap().len(), 7);
    assert_eq!(value["table"][0]["depth"], 6);
    assert_eq!(value["table"][0]["bits_per_key"], 0);
    assert_eq!(value["table"][1]["depth"], 7);
    assert_eq!(value["table"][1]["bits_per_key"], 2);
    assert_eq!(value["table"][2]["depth"], 12);
    assert_eq!(value["table"][2]["bits_per_key"], 9);
    assert_eq!(value["control"].as_array().unwrap().len(), 7);
    assert_eq!(value["control"][0]["bits_per_key"], 384);
    assert_eq!(value["control"][1]["bits_per_key"], 455);
    assert_eq!(value["control"][2]["bits_per_key"], 780);
    assert_eq!(value["escapes"]["second_paid_probe"]["credited"], false);
    let line = serde_json::to_string(&value).expect("compact page colours report");
    println!("\nQOREDB_PAGE_COLOURS {line}");
}
