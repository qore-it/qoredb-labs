use crate::model::*;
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

fn directory_rows() -> Vec<Value> {
    WORKLOADS
        .iter()
        .map(|&kind| {
            let distinct = kind.distinct_changed();
            let dir_writes = directory_write_bytes(distinct);
            let suffix = suffix_installed_bytes();
            let total_writes = add(suffix, dir_writes);
            json!({
                "workload": kind.name(),
                "directory_entry_updates": n64(distinct),
                "directory_write_bytes": n64(dir_writes),
                "ingress": {
                    "suffix_record_copies": n64(SUFFIX_COPIES),
                    "suffix_bytes": n64(suffix),
                    "seed_record_copies": 0,
                    "seed_bytes": 0,
                    "total_record_copies": n64(SUFFIX_COPIES),
                    "total_record_bytes": n64(suffix)
                },
                "writes": {
                    "record_writes": n64(SUFFIX_COPIES),
                    "record_bytes": n64(suffix),
                    "directory_write_bytes": n64(dir_writes),
                    "total_bytes": n64(total_writes)
                },
                "verification": {
                    "record_readback_checks": n64(SUFFIX_COPIES),
                    "record_readback_bytes": n64(suffix),
                    "directory_readback_bytes": n64(dir_writes),
                    "total_bytes": n64(total_writes)
                },
                "restore_to_a": {
                    "selected_records": n64(UPDATES),
                    "bytes": n64(suffix_bytes()),
                    "readback_bytes": n64(suffix_bytes())
                },
                "updates_missed_by_a": n64(UPDATES),
                "permanent_b_loss_repair_bytes":n64(third_prepaid_bytes()+suffix_bytes()),
                "base_seeds_discardable_after_refence": 0,
                "base_seed_bytes_discardable_before_refence": 0
            })
        })
        .collect()
}

fn exception_rows() -> Vec<Value> {
    WORKLOADS
        .iter()
        .map(|&kind| {
            let row = exception_row(kind);
            let entry_writes = mul(row.accepted_entries, EXCEPTION_ENTRY_BYTES);
            let total_writes = add(row.accepted_record_bytes, entry_writes);
            json!({
                "workload": kind.name(),
                "required_entries": n64(row.required_entries),
                "accepted_entries": n64(row.accepted_entries),
                "accepted_updates_until_stall": n64(row.accepted_updates),
                "refused_or_deferred_updates": n64(row.stalled_updates),
                "first_stall_turn": n64(row.first_stall_turn),
                "required_bytes_if_unbounded": n64(row.required_bytes),
                "over_hot_cap_entries": n64(row.over_cap_entries),
                "over_hot_cap_bytes": n64(row.over_cap_bytes),
                "ingress": {
                    "suffix_record_copies": n64(row.accepted_copies),
                    "suffix_bytes": n64(row.accepted_record_bytes),
                    "seed_record_copies": 0,
                    "seed_bytes": 0,
                    "total_record_copies": n64(row.accepted_copies),
                    "total_record_bytes": n64(row.accepted_record_bytes)
                },
                "writes": {
                    "record_writes": n64(row.accepted_copies),
                    "record_bytes": n64(row.accepted_record_bytes),
                    "exception_entry_writes": n64(row.accepted_entries),
                    "exception_entry_bytes": n64(entry_writes),
                    "total_bytes": n64(total_writes)
                },
                "verification": {
                    "record_readback_checks": n64(row.accepted_copies),
                    "record_readback_bytes": n64(row.accepted_record_bytes)
                },
                "restore_to_a_accepted": {
                    "selected_records": n64(row.accepted_updates),
                    "bytes": n64(row.accepted_restore_bytes),
                    "readback_bytes": n64(row.accepted_restore_bytes)
                },
                "updates_missed_by_a_accepted": n64(row.accepted_updates),
                "permanent_b_loss_repair_bytes_accepted":n64(third_prepaid_bytes()+row.accepted_restore_bytes),
                "base_seeds_discardable_after_refence": 0,
                "base_seed_bytes_discardable_before_refence": 0
            })
        })
        .collect()
}

pub fn build() -> Value {
    let third_copies = third_prepaid_copies();
    let third_bytes = third_prepaid_bytes();
    let dir_bytes = directory_bytes(TARGETS);
    json!({
        "fixed_ab_blocking": {
            "placement": "fixed_AB",
            "suffix_accepted_while_a_offline": false,
            "first_wait_turn": 1,
            "blocked_turns": n64(TURNS),
            "offered_updates": n64(UPDATES),
            "accepted_updates": 0,
            "refused_or_deferred_updates": n64(UPDATES),
            "total_seeds": 0,
            "seed_bytes": 0,
            "ingress_bytes": 0,
            "write_record_copies": 0,
            "write_record_bytes": 0,
            "verification_checks": 0,
            "verification_bytes": 0,
            "restore_to_a_selected_records": 0,
            "restore_to_a_bytes": 0,
            "updates_missed_by_a": 0,
            "base_seeds_discardable_after_refence": 0,
            "base_seed_bytes_discardable_before_refence": 0,
            "post_refence_catchup_record_copies": n64(fixed_ab_catchup_copies()),
            "post_refence_catchup_bytes": n64(fixed_ab_catchup_bytes()),
            "post_refence_catchup_verification_bytes": n64(fixed_ab_catchup_bytes())
        },
        "all_third_prepaid": {
            "placement": "complete_third_copy_on_C",
            "prepaid_copies": n64(third_copies),
            "total_seeds": n64(third_copies),
            "peak_seeds": n64(third_copies),
            "seed_bytes": n64(third_bytes),
            "ingress": {
                "suffix_record_copies": n64(SUFFIX_COPIES),
                "suffix_bytes": n64(suffix_installed_bytes()),
                "seed_record_copies": n64(third_copies),
                "seed_bytes": n64(third_bytes),
                "total_record_copies": n64(add(SUFFIX_COPIES, third_copies)),
                "total_record_bytes": n64(add(suffix_installed_bytes(), third_bytes))
            },
            "writes": {
                "record_writes": n64(add(SUFFIX_COPIES, third_copies)),
                "record_bytes": n64(add(suffix_installed_bytes(), third_bytes)),
                "grant_entry_writes": 0
            },
            "verification": {
                "record_readback_checks": n64(add(SUFFIX_COPIES, third_copies)),
                "record_readback_bytes": n64(add(suffix_installed_bytes(), third_bytes))
            },
            "restore_to_a": {
                "selected_records": n64(UPDATES),
                "bytes": n64(suffix_bytes()),
                "readback_bytes": n64(suffix_bytes())
            },
            "updates_missed_by_a": n64(UPDATES),
            "permanent_b_loss_repair_bytes":n64(suffix_bytes()),
            "permanent_b_loss_prepaid_plus_repair_bytes":n64(third_bytes+suffix_bytes()),
            "base_seed_bytes_discardable_after_refence_without_another_copy":0,
            "base_seed_bytes_discardable_before_refence": 0,
            "grants_over_hot_cap_bytes": 0,
            "side_budget_if_charged": side_json(&side_budget_single_burst(third_copies))
        },
        "latest_per_target_directory": {
            "placement": "per_target_first_change_directory",
            "directory_entries": n64(TARGETS),
            "directory_bytes": n64(dir_bytes),
            "reserved_common_bytes": n64(DIRECTORY_RESERVED_BYTES),
            "fits_hot_header": directory_fits_header(TARGETS),
            "over_hot_header_bytes": n64(directory_over_header_bytes(TARGETS)),
            "over_usable_header_bytes": n64(directory_over_usable_bytes(TARGETS)),
            "extra_address_lookups_per_target": n64(DIRECTORY_EXTRA_LOOKUPS),
            "marker_via_routing_alternative": true,
            "total_seeds": 0,
            "seed_bytes": 0,
            "by_workload": directory_rows()
        },
        "bounded_exception_triples": {
            "placement": "bounded_exact_exceptions_to_fixed_A",
            "entry_format": "u16_key_plus_u8_first_change_turn",
            "entry_bytes": n64(EXCEPTION_ENTRY_BYTES),
            "reserved_common_bytes": n64(RESERVED_COMMON_BYTES),
            "max_entries": n64(EXCEPTION_MAX_ENTRIES),
            "full_header_bytes": n64(exception_bytes(EXCEPTION_MAX_ENTRIES)),
            "evicts_late_history_on_overwrite": false,
            "total_seeds": 0,
            "seed_bytes": 0,
            "by_workload": exception_rows()
        }
    })
}
