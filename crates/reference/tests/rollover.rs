//! File-backed rollover of one permanent event source across capacity and format change.

#[path = "rollover/codec.rs"]
mod codec;
#[path = "rollover/control.rs"]
mod control;
#[path = "rollover/directory.rs"]
mod directory;
#[path = "rollover/faults.rs"]
mod faults;
#[path = "rollover/files.rs"]
mod files;
#[path = "rollover/format.rs"]
mod format;
#[path = "rollover/growth.rs"]
mod growth;
#[path = "rollover/replay.rs"]
mod replay;
#[path = "rollover/report.rs"]
mod report;
#[path = "rollover/schema.rs"]
mod schema;
#[path = "rollover/store.rs"]
mod store;
#[path = "rollover/support.rs"]
mod support;
#[path = "rollover/transition.rs"]
mod transition;
#[path = "rollover/tree.rs"]
mod tree;
#[path = "rollover/tree_ops.rs"]
mod tree_ops;
#[path = "rollover/tree_report.rs"]
mod tree_report;

use qoredb_goals::canonical::sha256_hex;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/rollover-protocol.md");

#[test]
fn deterministic_rollover_report() {
    let protocol_sha = sha256_hex(PROTOCOL);
    let value = report::build(&protocol_sha);
    assert_eq!(value["schema"], "qoredb-reference/rollover/v1");
    assert_eq!(value["protocol_sha256"], protocol_sha);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["flat_control"]["selector_kind"], "flat-full-rewrite");
    assert_eq!(value["flat_control"]["model"]["units"], 4);
    assert_eq!(value["flat_control"]["model"]["records"], 12);
    assert_eq!(value["flat_control"]["model"]["selector_revision"], 5);
    assert_eq!(
        value["flat_control"]["model"]["replaced_predecessor_retired"],
        true
    );
    assert_eq!(value["flat_control"]["checks"]["failed_switches"], 4);
    assert_eq!(
        value["flat_control"]["checks"]["interrupts_before_selection"],
        1
    );
    assert_eq!(
        value["flat_control"]["checks"]["interrupts_after_selection"],
        1
    );
    assert_eq!(value["flat_control"]["checks"]["unselected_not_adopted"], 1);
    assert_eq!(
        value["flat_control"]["checks"]["stale_selection_refusals"],
        1
    );
    assert_eq!(value["flat_control"]["checks"]["retirements"], 1);
    assert_eq!(value["flat_control"]["checks"]["capped_full_refusals"], 1);
    assert_eq!(value["flat_control"]["checks"]["capped_alias_refusals"], 2);
    assert_eq!(
        value["flat_control"]["checks"]["missing_selected_refusals"],
        1
    );
    assert_eq!(
        value["flat_control"]["checks"]["corrupt_selected_refusals"],
        1
    );
    assert_eq!(
        value["flat_control"]["checks"]["swapped_selected_refusals"],
        1
    );
    assert_eq!(
        value["flat_control"]["checks"]["torn_transaction_refusals"],
        1
    );
    assert_eq!(
        value["flat_control"]["checks"]["truncated_unit_refusals"],
        1
    );
    assert!(
        value["flat_control"]["checks"]["full_replays"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(value["flat_control"]["growth"].as_array().unwrap().len(), 4);
    assert_eq!(
        value["flat_control"]["counterexamples"]["beyond_u64"]["existing_client_claim"],
        false
    );
    assert_eq!(
        value["tree_selector"]["selector_kind"],
        "persistent-radix-path-copy"
    );
    assert_eq!(value["tree_selector"]["model"]["units"], 257);
    assert_eq!(value["tree_selector"]["model"]["records"], 771);
    assert_eq!(value["tree_selector"]["model"]["height"], 5);
    assert_eq!(value["tree_selector"]["model"]["predecessor_retired"], true);
    assert_eq!(
        value["tree_selector"]["root_level_increases"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        value["tree_selector"]["checks"]["tampered_fresh_digest_refusals"],
        1
    );
    assert_eq!(value["tree_selector"]["checks"]["interrupted_adds"], 1);
    assert_eq!(
        value["tree_selector"]["checks"]["interrupted_replacements_before"],
        1
    );
    assert_eq!(
        value["tree_selector"]["checks"]["interrupted_replacements_after"],
        1
    );
    assert_eq!(
        value["tree_selector"]["request_scans"]["late_retry_scan"]["segments_scanned"],
        257
    );
    let line = serde_json::to_string(&value).expect("compact rollover report");
    println!("\nQOREDB_ROLLOVER {line}");
}
