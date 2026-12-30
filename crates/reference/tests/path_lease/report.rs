//! Compact path-lease evidence report.

use super::{controls, scenario};
use serde_json::{Value, json};

pub fn build(protocol_sha: &str) -> Value {
    let run = scenario::run();
    let collector = controls::collector_controls(&run.events, &run.reader_spans);
    let renewal = controls::renewal_003_control();
    let pre = &run.pre_teardown_oracle;
    let teardown = &run.teardown_oracle;
    let work = &run.total_work;
    let flat_cumulative = run.flat_cumulative;
    let data_cumulative = run.data_cumulative;
    let path_nodes = work.node_bytes_written;
    let path_units = work.unit_bytes_written;
    let path_pages = path_nodes + path_units;
    let state_bytes = work.state_bytes_written;
    let flat_plus_units = flat_cumulative + data_cumulative;
    let max_hot_reads = run.value["checks"]["max_hot_update_reads"].clone();
    let max_hot_writes = run.value["checks"]["max_hot_update_writes"].clone();
    let max_path_pages = run.value["checks"]["max_path_pages_written"].clone();
    let scenario_value = run.value;
    let height_changes = run.checks.height_changes;
    let replacement_count = run.checks.replacements;
    let updates = run.checks.updates;
    let restarts = run.restarts;
    let superseded_pages = collector["superseded_entries"]
        .as_u64()
        .expect("superseded entries");
    let freed_before_teardown = superseded_pages
        .checked_sub(pre.leased_unreachable_pages)
        .unwrap();

    let rollover_control = json!({
        "selector_kind": "flat-full-rewrite",
        "basis": "persistent radix path-copy pages retained and collected incrementally",
        "flat_selector_rewrite_bytes_cumulative": flat_cumulative,
        "full_unit_rewrite_bytes_cumulative": data_cumulative,
        "flat_plus_full_unit_rewrite_bytes": flat_plus_units,
        "path_copy_node_bytes_cumulative": path_nodes,
        "path_copy_unit_bytes_cumulative": path_units,
        "path_copy_incremental_page_bytes_cumulative": path_pages,
        "saved_page_bytes_vs_flat_and_full_rewrite": flat_plus_units.saturating_sub(path_pages),
        "state_serialization_bytes_priced_separately": state_bytes,
        "state_saves": work.state_saves,
        "state_serialization_label": "full JSON state rewrite per save (selector, leases, retired queue, unselected journal, policy, pins, cursor); not an engine format or incremental metadata claim",
        "retained_pages_note": "immutable old pages retained only while leased; unleased superseded pages retired"
    });
    let controls_value = json!({
        "collectors": collector,
        "rollover_paid_control": rollover_control,
        "renewal_003": renewal
    });

    let replay_work = json!({
        "state_bytes_written": work.state_bytes_written,
        "state_bytes_read": work.state_bytes_read,
        "logical_views": work.logical_views,
        "logical_segments_read": work.logical_segments_read,
        "logical_cursor_records": work.cursor_records,
        "transaction_redeliveries": work.transaction_redeliveries,
        "transaction_members_redelivered": work.transaction_members_redelivered
    });
    let comparison = json!({
        "updates": updates,
        "replacements": replacement_count,
        "height_changes": height_changes,
        "reopens": restarts,
        "total_superseded_pages": superseded_pages,
        "path_lease_freed_before_pre_teardown": freed_before_teardown,
        "path_lease_held_at_pre_teardown": pre.leased_unreachable_pages,
        "path_lease_pre_teardown_live_borrows": 4,
        "path_lease_pre_teardown_abandoned_borrows": 1,
        "path_lease_pre_teardown_retained_pages": pre.actual_files,
        "path_lease_pre_teardown_reachable_pages": pre.reachable_pages,
        "path_lease_pre_teardown_leased_unreachable_pages": pre.leased_unreachable_pages,
        "path_lease_pre_teardown_retired_pending": pre.retired_pending,
        "pre_teardown_is_checkpoint_not_tracked_maximum": true,
        "path_lease_teardown_files": teardown.actual_files,
        "path_lease_teardown_reachable_pages": teardown.reachable_pages,
        "path_lease_teardown_retained_bytes": teardown.reachable_bytes,
        "oldest_reader_max_deferred_pages": collector["oldest_reader"]["max_deferred_pages"],
        "oldest_reader_freed_while_stalled": collector["oldest_reader"]["freed_while_stalled"],
        "never_collect_retained_pages": collector["never_collect"]["retained_pages_teardown"],
        "per_reader_cost_pages_at_height_4": 5,
        "per_reader_cost_rule": "one unit and one node per level at acquisition, logarithmic in unit count",
        "hot_update_max_reads": max_hot_reads,
        "hot_update_max_writes": max_hot_writes,
        "hot_update_max_path_pages_written": max_path_pages,
        "hidden_history_scan_on_update": false,
        "pinned_view_linear_prefix_scan": true,
        "pinned_view_rule": "view_through scans selected segments from record zero through the pin; replay work, not a bounded path lookup",
        "cursor_resume_rule": "resume_transaction returns one full multi-member Record per call and accepts any logical record token inside a storage unit",
        "serialization_and_replay_priced_separately": replay_work
    });

    let admission = json!({
        "max_live_borrows": super::schema::MAX_LIVE_BORROWS,
        "refusal": "BorrowBudgetFull"
    });
    let pending = json!({
        "max_pending_unselected_files": super::schema::MAX_PENDING_UNSELECTED_FILES,
        "refusal": "PendingBudgetFull",
        "cleanup_before_retry": true,
        "mid_stage_crash_supported": false,
        "note": "checked cap and cleanup are demonstrated at selected stage boundaries; files written before journal save are not crash-protected"
    });
    let views = json!({
        "pinned_view": "linear prefix scan of selected segments from zero through the pin; not bounded lookup",
        "cursor": "one whole multi-member Record per call; token may start inside a storage unit; catches up at head",
        "policy_failure": "denied or erased member refuses the whole record/release, never a partial member set"
    });
    let finite = json!({
        "radix": super::tree::RADIX,
        "units": 65,
        "records": 195,
        "height": 4,
        "height_changes": 3,
        "lease_pages_per_reader": 5,
        "retire_queue": "scan the pending retire set, not the tree; check each page against active borrows",
        "unselected": "staged paths journaled, capped and cleaned without adopting or scanning"
    });
    let limits = json!({
        "trust": "trusted current selector, current policy authority, immutable page digests and trusted local files",
        "durability": "page and state files synced; state switch is atomic rename; no crash/power-loss or media claim",
        "concurrency": "single writer serializes selector validation, lease registration and retirement; interrupted acquisition restarts before use",
        "acquisition": "complete path traversal read before atomic lease registration; stale selector changes restart; pages bound by path length",
        "expiry": "none; no clock timeout or lease expiry; explicit release with duplicate-release idempotence",
        "admission": admission,
        "pending_staging": pending,
        "views": views,
        "pre_teardown_checkpoint": "sampled pre-teardown state, not a tracked maximum including in-flight staged files (staged files bounded by pending cap)",
        "state_serialization": "full JSON state rewrite per save; priced separately from incremental path pages",
        "finite": finite,
        "scope": "local deterministic serialized Rust model with actual immutable files and transaction pages; no hardware timing, crash, device, service, qualification or deployment claim"
    });

    json!({
        "schema": "qoredb-reference/path-lease/v1",
        "protocol_sha256": protocol_sha,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "scenario": scenario_value,
        "controls": controls_value,
        "comparison": comparison,
        "limits": limits
    })
}
