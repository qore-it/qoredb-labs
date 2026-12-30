//! Deterministic synthetic report for adaptive clock-page lookup.

use serde_json::{Value, json};

use super::layout::{
    Aggregate, DepthRow, RESIDENT_BUDGET_BYTES, aggregate, depth_row, rows as layout_rows,
};
use super::ledger::Params;

fn depth_json(row: &DepthRow) -> Value {
    json!({
        "depth": row.depth,
        "nav_pages": row.nav_pages,
        "nav_header_bytes": row.nav_header_bytes,
        "nav_entry_bytes": row.nav_entry_bytes,
        "nav_padding_bytes": row.nav_padding_bytes,
        "nav_total_bytes": row.nav_total_bytes,
        "selector_pages": row.selector_pages,
        "selector_header_bytes": row.selector_header_bytes,
        "selector_entry_bytes": row.selector_entry_bytes,
        "selector_padding_bytes": row.selector_padding_bytes,
        "selector_total_bytes": row.selector_total_bytes,
        "resident_clock_bytes": row.resident_clock_bytes,
        "page_colours_floor_bits": row.page_colours_floor_bits,
        "page_colours_floor_bytes": row.page_colours_floor_bytes,
        "selector_page_bits": row.selector_page_bits,
        "page_colours_control_bits": row.page_colours_control_bits,
        "dense_nav_pages": row.dense_nav_pages,
        "dense_nav_entry_bytes": row.dense_nav_entry_bytes,
        "dense_nav_header_bytes": row.dense_nav_header_bytes,
        "dense_nav_total_bytes": row.dense_nav_total_bytes,
        "dense_resident_clock_bytes": row.dense_resident_clock_bytes,
        "dense_recorded_pin_nav_reads": row.dense_recorded_pin_nav_reads,
        "sparse_recorded_pin_nav_reads": row.sparse_recorded_pin_nav_reads,
        "effective_pin_nav_reads": row.effective_pin_nav_reads,
        "fallback_status": row.fallback_status,
        "fallback_nav_sectors": row.fallback_nav_sectors,
        "fallback_nav_bytes": row.fallback_nav_bytes
    })
}

fn aggregate_json(agg: &Aggregate) -> Value {
    json!({
        "pb": agg.pb,
        "depth": agg.depth,
        "versions": agg.versions,
        "keys": agg.keys,
        "nav_total_one_copy": agg.nav_total_one,
        "nav_total_four_copies": agg.nav_total_four,
        "selector_total_one_copy": agg.selector_total_one,
        "selector_total_four_copies": agg.selector_total_four,
        "resident_clock_one_copy": agg.resident_clock_one,
        "resident_clock_four_copies": agg.resident_clock_four,
        "page_colours_floor_bits_one_copy": agg.page_colours_floor_bits_one,
        "page_colours_floor_bits_four_copies": agg.page_colours_floor_bits_four,
        "page_colours_floor_one_copy": agg.page_colours_floor_one,
        "page_colours_floor_four_copies": agg.page_colours_floor_four,
        "page_colours_rounding": "aggregate bits across all keys, then div_ceil(8); copies multiply bits before rounding",
        "nav_exceeds_resident_budget": agg.nav_exceeds_resident,
        "resident_clock_exceeds_resident_budget": agg.resident_exceeds_resident,
        "page_colours_one_exceeds_resident": agg.page_colours_one_exceeds_resident,
        "page_colours_four_exceeds_resident": agg.page_colours_four_exceeds_resident,
        "resident_budget_bytes": RESIDENT_BUDGET_BYTES
    })
}

fn cut_json(row: &super::cuts::CutRow) -> Value {
    json!({
        "depth": row.depth,
        "split_recorded": row.split_recorded,
        "queries": row.queries,
        "live_answers": row.live_answers,
        "deleted_answers": row.deleted_answers,
        "absent_answers": row.absent_answers,
        "scan_total_sectors": row.scan_total_sectors,
        "scan_max_sectors": row.scan_max_sectors,
        "resident_total_sectors": row.resident_total_sectors,
        "resident_max_sectors": row.resident_max_sectors,
        "resident_bytes_per_key": row.resident_bytes_per_key,
        "adaptive_total_sectors": row.adaptive_total_sectors,
        "adaptive_max_sectors": row.adaptive_max_sectors,
        "complete_cut_total_sectors": row.complete_cut_total_sectors,
        "complete_cut_max_sectors": row.complete_cut_max_sectors,
        "partial_cut_total_sectors": row.partial_cut_total_sectors,
        "partial_cut_max_sectors": row.partial_cut_max_sectors,
        "volume_exact_bytes": row.volume_exact_bytes,
        "volume_sector_bytes": row.volume_sector_bytes,
        "volume_sectors": row.volume_sectors,
        "sector_agreement": row.sector_agreement
    })
}

fn history_json(history: &super::checks::HistoryStats) -> Value {
    json!({
        "cases": history.cases,
        "branches": history.branches,
        "versions_created": history.versions_created,
        "snapshots": history.snapshots,
        "base_snapshots": history.base_snapshots,
        "inherited_snapshots": history.inherited_snapshots,
        "immutable_parent_checks": history.immutable_parent_checks,
        "sibling_divergence_checks": history.sibling_divergence_checks,
        "lookup_pairs": history.lookup_pairs,
        "selected_reads": history.selected_reads,
        "live_winners": history.live_winners,
        "absent_lookups": history.absent_lookups,
        "deleted_winners": history.deleted_winners,
        "tie_lookups": history.tie_lookups,
        "late_tie_lookups": history.late_tie_lookups,
        "pins_inside_history": history.pins_inside_history,
        "old_fork_lookups": history.old_fork_lookups,
        "deletes_seen": history.deletes_seen,
        "restores_seen": history.restores_seen,
        "corrections_seen": history.corrections_seen,
        "nav_entries_built": history.nav_entries_built,
        "selector_entries_built": history.selector_entries_built,
        "nav_pages_built": history.nav_pages_built,
        "selector_pages_built": history.selector_pages_built,
        "multi_page_lookups": history.multi_page_lookups,
        "damage_probes": history.damage_probes,
        "missing_nav_checks": history.missing_nav_checks,
        "corrupted_nav_checks": history.corrupted_nav_checks,
        "stale_nav_checks": history.stale_nav_checks,
        "missing_selector_checks": history.missing_selector_checks,
        "corrupted_selector_checks": history.corrupted_selector_checks,
        "stale_selector_checks": history.stale_selector_checks,
        "denied_nav_checks": history.denied_nav_checks,
        "denied_selector_checks": history.denied_selector_checks,
        "revoked_checks": history.revoked_checks,
        "false_negative_rejected": history.false_negative_rejected,
        "incomplete_nav_checks": history.incomplete_nav_checks,
        "resurrection_controls_rejected": history.resurrection_controls_rejected,
        "resurrecting_older_live_controls": history.resurrecting_older_live_controls,
        "reopen_checks": history.reopen_checks,
        "move_checks": history.move_checks,
        "later_append_checks": history.later_append_checks,
        "append_stale_checks": history.append_stale_checks,
        "range_checks": history.range_checks,
        "range_gap_empty_checks": history.range_gap_empty_checks,
        "range_refused_checks": history.range_refused_checks,
        "range_missing_checks": history.range_missing_checks,
        "range_corrupted_checks": history.range_corrupted_checks,
        "range_incomplete_checks": history.range_incomplete_checks
    })
}

pub fn build(
    protocol_sha: &str,
    second_growth_sha: &str,
    page_colours_sha: &str,
    folio_sha: &str,
    params: &Params,
) -> Value {
    let history = super::checks::validate();
    let layout = super::layout::validate();
    let cuts = super::cuts::validate();
    let price = super::price::build(params);
    let named = price["named_loss_classes"].as_array().expect("named rows");
    let two = &named[0];
    let ten = &named[1];
    let audit_best = price["placement_screens"]
        .as_array()
        .expect("screens")
        .iter()
        .find(|row| row["pb"] == 2 && row["body"] == "cyclic" && row["range"] == 3)
        .expect("2 PB cyclic range 3")["audit_only"]
        .clone();
    let aggregates: Vec<Value> = [2u64, 10u64]
        .into_iter()
        .flat_map(|pb| {
            [24u64, 31, 32, 384, 1536]
                .into_iter()
                .map(move |depth| aggregate(pb, depth))
        })
        .map(|agg| aggregate_json(&agg))
        .collect();
    let depths: Vec<Value> = layout_rows().iter().map(depth_json).collect();
    let rows: Vec<Value> = super::cuts::rows().iter().map(cut_json).collect();
    json!({
        "schema": "qoredb-goals/clock-page/v1",
        "marker": "QOREDB_CLOCK_PAGE",
        "protocol_sha256": protocol_sha,
        "second_growth_protocol_sha256": second_growth_sha,
        "page_colours_protocol_sha256": page_colours_sha,
        "folio_protocol_sha256": folio_sha,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "model": {
            "page_bytes": 512,
            "header_bytes": 32,
            "nav_entry_bytes": 16,
            "nav_capacity": 30,
            "selector_entry_bytes": 80,
            "selector_capacity": 6,
            "dense_nav_entry_bytes": 8,
            "dense_nav_capacity": 60,
            "max_nav_pages": 16,
            "body_sectors": 2,
            "first_nav_overflow_depth": layout.first_overflow,
            "dense_first_nav_overflow_depth": layout.dense_first_overflow,
            "layout_rows": layout.rows,
            "layout_boundary_checks": layout.boundary_checks,
            "trusted_cut_count": true,
            "scan_oracle": "test-only; never called by lookup or range",
            "history": history_json(&history)
        },
        "layout": {
            "depths": depths,
            "aggregates_901_f_versions": aggregates,
            "controls": {
                "page_colours_floor_bits_24": depth_row(24).page_colours_floor_bits,
                "page_colours_control_bits_384": depth_row(384).page_colours_control_bits,
                "ordinal_selector_bits_24": depth_row(24).selector_page_bits,
                "winning_rank_known_before_read": false,
                "note": "page-colours floor names a selector page in advance; adaptive nav reads clocks then uses ordinal rank/6"
            }
        },
        "cuts": {
            "d054_control": "D054-inspired logical control, not a replay; materialized volume clocks are priced, not a free oracle",
            "volume_clock_entry_bytes": 16,
            "volume_header_bytes": 32,
            "sector_bytes": 512,
            "resident_clock_entry_bytes": 16,
            "volume_sector_rounding": "each materialized volume vector exact bytes rounded up to whole 512 B sectors",
            "resident_vector_built_once": true,
            "volume_vectors_built_once": true,
            "rows": rows,
            "stats": {
                "rows": cuts.rows,
                "total_queries": cuts.total_queries,
                "agreement": cuts.agreement
            }
        },
        "price": price,
        "findings": {
            "direct_extra_sector_bps": 102_400_000,
            "two_pb_split_direct_peak_bps": two["direct_peak_bps"],
            "two_pb_split_direct_residual_bps": two["direct_residual_bps"],
            "two_pb_split_direct_fits_full": two["direct_fit_full"],
            "two_pb_split_audit_only_peak_bps": two["audit_only_peak_bps"],
            "two_pb_split_audit_only_residual_bps": two["audit_only_residual_bps"],
            "two_pb_split_audit_only_fits_full": two["audit_only_fit_full"],
            "two_pb_split_stress_fits_full": two["stress_fit_full"],
            "two_pb_split_stress_residual_bps": two["stress_residual_bps"],
            "two_pb_split_audit_lower_bound_bps": two["audit_bps"],
            "two_pb_audit_only_best_shared": audit_best,
            "two_pb_degraded_all_200k": two["direct_assumes_all_200k_degraded"],
            "two_pb_max_degraded_retry_lookups_per_s": two["direct_max_degraded_retry_lookups_per_s"],
            "two_pb_audit_only_degraded_all_200k": two["audit_only_assumes_all_200k_degraded"],
            "two_pb_audit_only_max_degraded_retry_lookups_per_s": two["audit_only_max_degraded_retry_lookups_per_s"],
            "two_pb_deep_384_placement_fits": price["deep_fallback"][0]["audit_only_placement"]["full_fit"],
            "ten_pb_split_direct_fits_full": ten["direct_fit_full"],
            "ten_pb_split_audit_only_fits_full": ten["audit_only_fit_full"],
            "ten_pb_split_stress_fits_full": ten["stress_fit_full"],
            "joint_margin_exclusion": "2 PB cyclic range 3 audit-only lower bound is negative; stress install/repair is a stress scenario, not a necessary lower bound; 10 PB arithmetic is conditional only",
            "repeat_clock_general_case": false
        },
        "limits": "Synthetic bounded model only. No scan oracle in lookup or range; independent scan is test-only. Cuts are D054-inspired logical control with materialized volume clocks and resident clocks priced, not a replay or hidden oracle. No engine, deployment, installation, physical fault or timing evidence. The one-page floor is control only; the adaptive page changes one-probe condition only. Repeated clocks are not the general case."
    })
}
