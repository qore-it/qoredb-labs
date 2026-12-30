use crate::model::*;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

fn n64(value: u128) -> u64 {
    u64::try_from(value).expect("reported integer fits JSON u64")
}

fn side_json(side: &SideBudget) -> Value {
    json!({
        "budget_per_turn": n64(SIDE_BUDGET),
        "instant_burst_peak": n64(side.instant_burst_peak),
        "instant_shortfall_peak": n64(side.instant_shortfall_peak),
        "instantaneous_requires_wait": side.instant_shortfall_peak > 0,
        "first_wait_turn": n64(side.first_wait_turn),
        "total_excess_over_budget": n64(side.total_excess_over_budget),
        "max_backlog": n64(side.max_backlog),
        "end_debt": n64(side.end_debt),
        "waiting_turns": n64(side.waiting_turns)
    })
}

fn tile_json(row: &TileRow) -> Value {
    let seed_bytes = mul(row.total_seeds, TARGET_BYTES);
    let peak_seed_bytes = mul(row.side.instant_burst_peak, TARGET_BYTES);
    let suffix_copies = SUFFIX_COPIES;
    let suffix_ingress = suffix_installed_bytes();
    let total_copies = add(suffix_copies, row.total_seeds);
    let total_bytes = add(suffix_ingress, seed_bytes);
    let grant_over = grants_over_cap(row.tiles_total);
    let base = third_prepaid_bytes();
    let later = base - seed_bytes + suffix_bytes();
    // One surviving home lacks the original prefix, the other lacks
    // the suffix. Assume every seeding byte is independently reusable.
    assert_eq!(seed_bytes + later, base + suffix_bytes());
    json!({
        "workload": row.workload.name(),
        "tile_size_w": n64(row.tile_size),
        "tiles_total": n64(row.tiles_total),
        "grant_bytes": n64(RESERVED_COMMON_BYTES+row.tiles_total),
        "clock_bytes": n64(row.tiles_total),
        "grant_fits_header": grants_fit(row.tiles_total),
        "grants_over_hot_cap_entries": n64(grant_over),
        "grants_over_hot_cap_bytes": n64(grant_over),
        "distinct_changed": n64(row.distinct_changed),
        "tiles_activated": n64(row.tiles_activated),
        "total_seeds": n64(row.total_seeds),
        "peak_tile_seeds": n64(row.peak_tile_seeds),
        "peak_turn_seeds": n64(row.side.instant_burst_peak),
        "peak_turn_activations": n64(row.peak_turn_activations),
        "seed_bytes_total": n64(seed_bytes),
        "peak_turn_seed_bytes": n64(peak_seed_bytes),
        "ingress": {
            "suffix_record_copies": n64(suffix_copies),
            "suffix_bytes": n64(suffix_ingress),
            "seed_record_copies": n64(row.total_seeds),
            "seed_bytes": n64(seed_bytes),
            "total_record_copies": n64(total_copies),
            "total_record_bytes": n64(total_bytes)
        },
        "writes": {
            "record_writes": n64(total_copies),
            "record_bytes": n64(total_bytes),
            "grant_entry_writes": n64(row.grant_entry_writes),
            "grant_entry_bytes": n64(row.grant_entry_writes),
            "total_bytes": n64(add(total_bytes, row.grant_entry_writes))
        },
        "verification": {
            "record_readback_checks": n64(total_copies),
            "record_readback_bytes": n64(total_bytes)
        },
        "restore_to_a": {
            "selected_records": n64(UPDATES),
            "bytes": n64(suffix_bytes()),
            "latest_only_bytes": n64(restore_latest_only_bytes(row.distinct_changed)),
            "readback_bytes": n64(suffix_bytes())
        },
        "permanent_b_loss":{
            "remaining_prefix_to_c":n64(base-seed_bytes),
            "suffix_to_a":n64(suffix_bytes()),
            "additional_copy_bytes_after_loss":n64(later),
            "seed_plus_repair_bytes_perfect_reuse":n64(seed_bytes+later),
            "seed_plus_repair_bytes_no_reuse":n64(seed_bytes+base+suffix_bytes())
        },
        "updates_missed_by_a": n64(UPDATES),
        "base_seeds_replaceable_after_refence_and_coverage": n64(row.total_seeds),
        "base_seed_bytes_replaceable_after_refence_and_coverage": n64(seed_bytes),
        "base_seed_bytes_discardable_before_refence": 0,
        "side_budget": side_json(&row.side)
    })
}

pub fn build(protocol_bytes: &[u8]) -> Value {
    let workloads: Vec<Value> = WORKLOADS
        .iter()
        .map(|&kind| {
            json!({
                "name": kind.name(),
                "distinct_changed": n64(kind.distinct_changed()),
                "updates": n64(UPDATES),
                "updates_missed_by_a": n64(UPDATES),
                "restore_selected_records": n64(UPDATES),
                "restore_bytes": n64(suffix_bytes()),
                "restore_latest_only_bytes": n64(restore_latest_only_bytes(kind.distinct_changed()))
            })
        })
        .collect();
    let mut tile_rows = Vec::new();
    for kind in WORKLOADS {
        for &tile_size in &TILE_SIZES {
            tile_rows.push(tile_json(&tile_row(kind, tile_size)));
        }
    }
    let tp = two_pb();
    let ratio_permille = mul(tp.worst_40_seed_bytes, 1_000) / tp.third_prepaid_bytes;
    let boundaries = json!({
        "usable_header_bytes": n64(USABLE_HEADER_BYTES),
        "grant_tiles_fit_max": n64(USABLE_HEADER_BYTES),
        "grant_tiles_over_min": n64(add(USABLE_HEADER_BYTES, 1)),
        "grant_over_min_bytes": n64(grants_over_cap(add(USABLE_HEADER_BYTES, 1))),
        "exception_max_entries": n64(EXCEPTION_MAX_ENTRIES),
        "exception_max_bytes": n64(exception_bytes(EXCEPTION_MAX_ENTRIES)),
        "exception_next_bytes": n64(exception_bytes(add(EXCEPTION_MAX_ENTRIES, 1))),
        "directory_max_targets_fitting": n64(USABLE_HEADER_BYTES),
        "directory_fits_at_max": directory_fits_header(USABLE_HEADER_BYTES),
        "directory_fits_next": directory_fits_header(add(USABLE_HEADER_BYTES, 1)),
        "first_stall_turn_at_capacity": n64(EXCEPTION_MAX_ENTRIES / EDITS_PER_TURN + 1)
    });
    json!({
        "schema": "qoredb-goals/freeze-cost/v1",
        "protocol_sha256": sha256_hex(protocol_bytes),
        "repair_protocol_sha256":sha256_hex(include_bytes!("../../../../docs/research/freeze-repair-protocol.md")),
        "synthetic": true,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "hardware_timing": false,
        "assumptions": {
            "sites": ["A", "B", "C"],
            "timeline": "A offline: AB closed through base; BC accept suffix turns 1..255 until A returns and B immediately fails",
            "contact": "one contact at arbitrary recorded cuts",
            "header_bytes": n64(HEADER_BYTES),
            "reserved_common_bytes": n64(RESERVED_COMMON_BYTES),
            "usable_header_bytes": n64(USABLE_HEADER_BYTES),
            "targets": n64(TARGETS),
            "target_bytes": n64(TARGET_BYTES),
            "turns": n64(TURNS),
            "edits_per_turn": n64(EDITS_PER_TURN),
            "suffix_updates": n64(UPDATES),
            "suffix_installed_copies": n64(SUFFIX_COPIES),
            "accepting_sites": n64(ACCEPTING_SITES),
            "verification": "one 472 B readback per installed record copy",
            "no_replay": true,
            "direct_installed_selected_records": true,
            "tile_assignment": "tile = target_id / W; one grant byte per tile encodes 255 suffix slots plus never",
            "clock_writes":"initialize each tile, change it once at activation",
            "exception_admission":"all forty targets or none; stop the dependent suffix",
            "hot_targets": "same target IDs 0..39 each turn",
            "clustered_targets": "40*turn+j",
            "dispersed_targets": "bit_reverse_16(40*turn+j)",
            "side_budget_seed_installs_per_turn": n64(SIDE_BUDGET),
            "hot_byte_capacity_optimistic_for_seed_budget": true,
            "credits_future_unconfirmed_installs": false,
            "base_seed_discard_only_after_refence": true
        },
        "workloads": workloads,
        "tile_screens": tile_rows,
        "controls": crate::controls::build(),
        "two_pb": {
            "conditional_all_live_bases": true,
            "payload_floor_bytes": n64(TARGET_2PB),
            "target_bytes": n64(TARGET_BYTES),
            "n_targets": n64(tp.n_targets),
            "tiles": n64(TILES_2PB),
            "grant_bytes": n64(RESERVED_COMMON_BYTES+TILES_2PB),
            "clock_bytes": n64(TILES_2PB),
            "grant_fits_header": grants_fit(TILES_2PB),
            "over_hot_cap_bytes": n64(grants_over_cap(TILES_2PB)),
            "base_tile_targets": n64(tp.base_tile),
            "remainder_tiles": n64(tp.remainder),
            "max_tile_targets": n64(tp.max_tile),
            "first_turn_distinct_tiles": n64(EDITS_PER_TURN),
            "one_byte_per_tile": true,
            "first_cold_group_seed_copies_worst": n64(tp.worst_40_tile_seeds),
            "first_cold_group_seed_bytes_worst": n64(tp.worst_40_seed_bytes),
            "first_cold_group_seed_copies_min": n64(tp.best_40_tile_seeds),
            "first_cold_group_seed_bytes_min": n64(tp.best_40_seed_bytes),
            "all_third_prepaid_copies": n64(tp.n_targets),
            "all_third_prepaid_bytes": n64(tp.third_prepaid_bytes),
            "tile_burst_exceeds_third_prepaid_bytes": tp.worst_40_seed_bytes > tp.third_prepaid_bytes,
            "tile_burst_to_third_permille": n64(ratio_permille),
            "fixed_ab_blocking": {
                "accepted_updates_while_a_offline": 0,
                "first_wait_turn": 1,
                "blocked_turns": n64(TURNS)
            },
            "side_budget": side_json(&tp.side)
        },
        "boundaries": boundaries
    })
}
