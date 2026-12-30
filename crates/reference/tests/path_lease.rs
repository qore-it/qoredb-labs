//! Detached path lease model: immutable path-copied pages, per-page borrows and retirement.

#[path = "path_lease/codec.rs"]
mod codec;
#[path = "path_lease/controls.rs"]
mod controls;
#[path = "path_lease/format.rs"]
mod format;
#[path = "path_lease/lease.rs"]
mod lease;
#[path = "path_lease/ops.rs"]
mod ops;
#[path = "path_lease/oracle.rs"]
mod oracle;
#[path = "path_lease/pages.rs"]
mod pages;
#[path = "path_lease/report.rs"]
mod report;
#[path = "path_lease/scenario.rs"]
mod scenario;
#[path = "path_lease/scenario_checks.rs"]
mod scenario_checks;
#[path = "path_lease/scenario_flow.rs"]
mod scenario_flow;
#[path = "path_lease/scenario_growth.rs"]
mod scenario_growth;
#[path = "path_lease/schema.rs"]
mod schema;
#[path = "path_lease/state.rs"]
mod state;
#[path = "path_lease/store.rs"]
mod store;
#[path = "path_lease/tree.rs"]
mod tree;

use qoredb_goals::canonical::sha256_hex;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/path-lease-protocol.md");

#[test]
fn reserve_the_incoming_height_before_writing() {
    use codec::Ordinal;
    use format::Format;
    use scenario::{records, segment_records};
    use schema::{DOMAIN, Refusal};
    let temp = tempfile::tempdir().unwrap();
    let all = records();
    let (mut tree, _, _) = store::Store::create(
        temp.path(),
        DOMAIN,
        Format::V1,
        "units/initial.v1",
        &segment_records(&all, 0),
    )
    .unwrap();
    for i in 1..=3 {
        tree.full_update(
            Ordinal(i),
            Format::V2,
            &format!("units/add-{i}.v2"),
            &segment_records(&all, i),
        )
        .unwrap();
    }
    for i in 1..=5 {
        tree.stage_update(
            Ordinal::ZERO,
            Format::V2,
            &format!("units/staged-{i}.v2"),
            &segment_records(&all, 0),
        )
        .unwrap();
    }
    assert_eq!(tree.state.unselected.len(), 10);
    let next = "units/new-level.v2";
    let append = |s: &mut store::Store| {
        s.stage_update(Ordinal(4), Format::V2, next, &segment_records(&all, 4))
    };
    assert!(matches!(append(&mut tree), Err(Refusal::PendingBudgetFull)));
    assert!(!temp.path().join(next).exists());
    assert_eq!(tree.collect_unselected().unwrap().deleted, 10);
    let job = append(&mut tree).unwrap();
    assert_eq!(tree.state.unselected.len(), 3);
    assert_eq!(tree.select_update(job).unwrap().candidate.height, 2);
}

#[test]
fn deterministic_path_lease_report() {
    let protocol_sha = sha256_hex(PROTOCOL);
    let value = report::build(&protocol_sha);
    assert_eq!(value["schema"], "qoredb-reference/path-lease/v1");
    assert_eq!(value["protocol_sha256"], protocol_sha);
    assert_eq!(value["synthetic"], true);
    assert_eq!(value["hardware_timing"], false);
    assert_eq!(value["qualification_evidence"], false);
    assert_eq!(value["promotion"], false);
    assert_eq!(value["deployment_authorized"], false);
    assert_eq!(value["scenario"]["model"]["segments"], 65);
    assert_eq!(value["scenario"]["model"]["height"], 4);
    assert_eq!(
        value["scenario"]["model"]["height_changes"]
            .as_array()
            .expect("height changes")
            .len(),
        3
    );
    assert!(
        value["scenario"]["model"]["replacements"]
            .as_u64()
            .expect("replacements")
            >= 3
    );
    let pre = &value["scenario"]["oracle"]["pre_teardown"];
    assert_eq!(pre["retired_pending"], pre["leased_unreachable_pages"]);
    assert_eq!(pre["leased_unreachable_pages"], 14);
    assert_eq!(value["scenario"]["oracle"]["teardown"]["leased_pages"], 0);
    assert_eq!(
        value["scenario"]["oracle"]["teardown"]["retired_pending"],
        0
    );
    assert_eq!(
        value["scenario"]["oracle"]["teardown"]["unselected_pending"],
        0
    );
    assert_eq!(value["scenario"]["oracle"]["teardown_clean"], true);
    assert_eq!(
        value["scenario"]["oracle"]["pre_teardown_is_checkpoint_not_tracked_maximum"],
        true
    );
    assert_eq!(value["scenario"]["checks"]["updates"], 73);
    assert_eq!(value["scenario"]["model"]["replacements"], 9);
    assert_eq!(value["scenario"]["checks"]["reopens"], 6);
    assert_eq!(
        value["scenario"]["checks"]["interrupted_before_selection"],
        1
    );
    assert_eq!(
        value["scenario"]["checks"]["interrupted_after_selection"],
        1
    );
    assert_eq!(value["scenario"]["checks"]["acquisition_restarts"], 1);
    assert_eq!(value["scenario"]["checks"]["borrow_budget_refusals"], 1);
    assert_eq!(value["scenario"]["checks"]["pending_cap_refusals"], 1);
    assert_eq!(value["scenario"]["checks"]["stage_cleanup_before_retry"], 1);
    assert_eq!(
        value["scenario"]["checks"]["premature_free_counterexamples"],
        1
    );
    assert_eq!(value["scenario"]["checks"]["failed_selection_refusals"], 1);
    assert_eq!(value["scenario"]["checks"]["missing_selected_refusals"], 1);
    assert_eq!(value["scenario"]["checks"]["corrupt_selected_refusals"], 1);
    assert_eq!(value["scenario"]["checks"]["logical_pin_checks"], 2);
    assert_eq!(value["scenario"]["checks"]["within_unit_token_checks"], 3);
    assert_eq!(
        value["scenario"]["checks"]["multi_member_records_checked"],
        199
    );
    assert_eq!(value["scenario"]["checks"]["transaction_redeliveries"], 1);
    assert_eq!(
        value["scenario"]["checks"]["transaction_members_redelivered"],
        3
    );
    assert_eq!(value["scenario"]["checks"]["abandoned_leased"], 1);
    assert_eq!(
        value["scenario"]["checks"]["old_borrow_stale_disclosure_refusals"],
        2
    );
    assert_eq!(
        value["scenario"]["checks"]["whole_release_policy_refusals"],
        2
    );
    assert_eq!(value["scenario"]["checks"]["unleased_edge_refusals"], 2);
    assert_eq!(value["scenario"]["checks"]["logical_cursor_resumes"], 195);
    assert_eq!(value["scenario"]["checks"]["independent_subtree_checks"], 2);
    assert_eq!(
        value["scenario"]["checks"]["independent_subtree_policy_checks"],
        2
    );
    assert_eq!(value["scenario"]["checks"]["copied_path_guard_refusals"], 1);
    assert_eq!(value["scenario"]["checks"]["copied_node_suffix_guard"], 1);
    assert_eq!(value["scenario"]["checks"]["max_path_pages_written"], 4);
    assert!(
        value["scenario"]["checks"]["max_hot_update_reads"]
            .as_u64()
            .expect("max hot reads")
            <= 40
    );
    assert_eq!(
        value["controls"]["collectors"]["oldest_reader"]["logical_cursor_alone_blocks_retirement"],
        false
    );
    assert_eq!(
        value["controls"]["renewal_003"]["duplicate_release_idempotent"],
        true
    );
    assert_eq!(
        value["controls"]["renewal_003"]["reverse"]["index_probes"],
        12
    );
    assert_eq!(
        value["controls"]["renewal_003"]["reverse"]["index_writes"],
        8
    );
    assert_eq!(
        value["controls"]["renewal_003"]["stalled_first_borrow"]["Reverse"]["cleanup_writes"],
        1
    );
    assert_eq!(
        value["controls"]["renewal_003"]["stalled_first_borrow"]["Frontier"]["cleanup_writes"],
        3
    );
    assert_eq!(
        value["controls"]["collectors"]["never_collect"]["retained_pages_teardown"],
        279
    );
    assert_eq!(
        value["controls"]["collectors"]["oldest_reader"]["max_deferred_pages"],
        189
    );
    assert_eq!(
        value["controls"]["collectors"]["oldest_reader"]["freed_while_stalled"],
        0
    );
    assert_eq!(value["comparison"]["total_superseded_pages"], 189);
    assert_eq!(
        value["comparison"]["path_lease_freed_before_pre_teardown"],
        175
    );
    assert_eq!(value["comparison"]["path_lease_held_at_pre_teardown"], 14);
    assert_eq!(value["comparison"]["oldest_reader_freed_while_stalled"], 0);
    assert_eq!(
        value["comparison"]["pre_teardown_is_checkpoint_not_tracked_maximum"],
        true
    );
    assert_eq!(value["comparison"]["pinned_view_linear_prefix_scan"], true);
    assert_eq!(
        value["limits"]["pending_staging"]["mid_stage_crash_supported"],
        false
    );
    assert!(
        value["controls"]["rollover_paid_control"]["saved_page_bytes_vs_flat_and_full_rewrite"]
            .as_u64()
            .expect("saved bytes")
            > 0
    );
    assert!(
        value["controls"]["rollover_paid_control"]["state_serialization_bytes_priced_separately"]
            .as_u64()
            .expect("state bytes")
            > 0
    );
    assert_eq!(
        value["limits"]["expiry"],
        "none; no clock timeout or lease expiry; explicit release with duplicate-release idempotence"
    );
    let line = serde_json::to_string(&value).expect("compact path-lease report");
    println!("\nQOREDB_PATH_LEASE {line}");
}
