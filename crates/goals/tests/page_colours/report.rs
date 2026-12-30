//! Deterministic synthetic report for the two-axis selector page bound.

use serde_json::{Value, json};

const DEPTHS: [u64; 7] = [6, 7, 12, 24, 96, 384, 1536];
const CAPACITY: u64 = 6;
const KEY_FACTOR: u64 = 901;
const FRAMES_2PB: u64 = 1_991_360_000;
const FRAMES_10PB: u64 = 9_991_360_000;
const COPIES: [u64; 2] = [1, 4];
const CONTROL_CLOCK_BITS: u64 = 64;

fn keys(depth: u64, frames: u64) -> u64 {
    (KEY_FACTOR * frames) / depth
}

fn bits_total(keys: u64, bits: u64, copies: u64) -> u64 {
    u64::try_from(u128::from(keys) * u128::from(bits) * u128::from(copies))
        .expect("total bits fit u64")
}

fn bound_row(depth: u64, capacity: u64) -> Value {
    let bits = super::bound::bits_per_key(depth, capacity);
    let keys_2pb = keys(depth, FRAMES_2PB);
    let keys_10pb = keys(depth, FRAMES_10PB);
    json!({
        "depth": depth,
        "bits_per_key": bits,
        "keys_2pb": keys_2pb,
        "bits_2pb_one_copy": bits_total(keys_2pb, bits, COPIES[0]),
        "bits_2pb_four_copies": bits_total(keys_2pb, bits, COPIES[1]),
        "keys_10pb": keys_10pb,
        "bits_10pb_one_copy": bits_total(keys_10pb, bits, COPIES[0]),
        "bits_10pb_four_copies": bits_total(keys_10pb, bits, COPIES[1])
    })
}

fn page_bits(depth: u64, capacity: u64) -> u64 {
    let pages = depth.div_ceil(capacity);
    let max_page = pages.saturating_sub(1);
    if max_page == 0 {
        0
    } else {
        u64::from(u64::BITS) - u64::from(max_page.leading_zeros())
    }
}

fn control_row(depth: u64) -> Value {
    let clock_bits = depth * CONTROL_CLOCK_BITS;
    let metadata_bits = depth * page_bits(depth, CAPACITY);
    let bits = clock_bits + metadata_bits;
    let keys_2pb = keys(depth, FRAMES_2PB);
    let keys_10pb = keys(depth, FRAMES_10PB);
    json!({
        "depth": depth,
        "clock_bits": CONTROL_CLOCK_BITS,
        "clock_bits_per_key": clock_bits,
        "page_metadata_bits_per_key": metadata_bits,
        "bits_per_key": bits,
        "bits_2pb_one_copy": bits_total(keys_2pb, bits, COPIES[0]),
        "bits_2pb_four_copies": bits_total(keys_2pb, bits, COPIES[1]),
        "bits_10pb_one_copy": bits_total(keys_10pb, bits, COPIES[0]),
        "bits_10pb_four_copies": bits_total(keys_10pb, bits, COPIES[1])
    })
}

fn escape_rows(capacity: u64) -> Vec<Value> {
    DEPTHS
        .iter()
        .map(|&depth| {
            json!({
                "depth": depth,
                "bits_per_key": super::bound::bits_per_key(depth, capacity)
            })
        })
        .collect()
}

pub fn build(protocol_sha: &str) -> Value {
    let exhaustion = super::model::exhaustive();
    let counterexamples = super::model::counterexamples();
    let history = super::history::validate();
    let table: Vec<Value> = DEPTHS
        .iter()
        .map(|&depth| bound_row(depth, CAPACITY))
        .collect();
    let control: Vec<Value> = DEPTHS.iter().map(|&depth| control_row(depth)).collect();
    json!({
        "schema": "qoredb-goals/page-colours/v1",
        "protocol_sha256": protocol_sha,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "exhaustion": {
            "depth": exhaustion.depth,
            "capacity": exhaustion.capacity,
            "permutations": exhaustion.permutations,
            "groupings": exhaustion.groupings,
            "labeled_partitions": exhaustion.labeled_partitions,
            "answer_pairs": exhaustion.answer_pairs,
            "pair_permutation_checks": exhaustion.pair_permutation_checks,
            "covered_min": exhaustion.covered_min,
            "covered_max": exhaustion.covered_max,
            "covered_total": exhaustion.covered_total,
            "max_cover_formula": exhaustion.max_cover_formula,
            "required_answer_pairs": exhaustion.required_answer_pairs,
            "floor_bits": exhaustion.floor_bits,
            "fixed_recording": {
                "answer_pairs": exhaustion.fixed_recording_answer_pairs,
                "covered_max": exhaustion.fixed_recording_covered_max
            },
            "fixed_effective": {
                "answer_pairs": exhaustion.fixed_effective_answer_pairs,
                "covered_max": exhaustion.fixed_effective_covered_max
            },
            "offline_regrouping": {
                "permutation_groupings": exhaustion.offline_permutation_groupings,
                "answer_pairs": exhaustion.offline_answer_pairs,
                "covered_min": exhaustion.offline_covered_min,
                "covered_max": exhaustion.offline_covered_max
            },
            "cross_cuts": {
                "pairs_per_permutation": exhaustion.cross_cut_pairs_per_permutation,
                "fixed_recording_checks": exhaustion.fixed_recording_cross_cut_checks,
                "fixed_recording_same": exhaustion.fixed_recording_cross_cut_same,
                "fixed_effective_checks": exhaustion.fixed_effective_cross_cut_checks,
                "fixed_effective_same": exhaustion.fixed_effective_cross_cut_same,
                "offline_checks": exhaustion.offline_cross_cut_checks,
                "offline_same": exhaustion.offline_cross_cut_same
            }
        },
        "counterexamples": {
            "axis_changes_rejected": counterexamples.axis_changes_rejected,
            "cross_page_pair_covered": counterexamples.cross_page_pair_covered,
            "seventh_version": {
                "depth": counterexamples.seventh_depth,
                "capacity": counterexamples.seventh_capacity,
                "bits_per_key": counterexamples.seventh_bits_per_key,
                "recorded_page": counterexamples.seventh_recorded_page,
                "effective_page": counterexamples.seventh_effective_page,
                "distinct_pages": counterexamples.seventh_distinct_pages
            }
        },
        "history": {
            "cases": history.cases,
            "versions_created": history.versions_created,
            "snapshots": history.snapshots,
            "base_snapshots": history.base_snapshots,
            "inherited_snapshots": history.inherited_snapshots,
            "immutable_parent_checks": history.immutable_parent_checks,
            "lookup_pairs": history.lookup_pairs,
            "axis_lookups": history.axis_lookups,
            "selected_reads": history.selected_reads,
            "agreements": history.agreements,
            "disagreements": history.disagreements,
            "tie_lookups": history.tie_lookups,
            "late_tie_lookups": history.late_tie_lookups,
            "deleted_winners": history.deleted_winners,
            "no_eligible": history.no_eligible,
            "deletes_seen": history.deletes_seen,
            "restores_seen": history.restores_seen,
            "corrections_seen": history.corrections_seen,
            "missing_page_checks": history.missing_page_checks,
            "missing_page_missing": history.missing_page_missing,
            "denied_checks": history.denied_checks,
            "denied_denied": history.denied_denied,
            "revoked_checks": history.revoked_checks,
            "revoked_revoked": history.revoked_revoked,
            "false_negative_rejected": history.false_negative_rejected,
            "resurrection_controls_rejected": history.resurrection_controls_rejected,
            "resurrecting_older_live_controls": history.resurrecting_older_live_controls,
            "route_metadata_entries": history.route_metadata_entries,
            "route_metadata_bits": history.route_metadata_bits
        },
        "folio_frames": {
            "factor": KEY_FACTOR,
            "frames_2pb": FRAMES_2PB,
            "frames_10pb": FRAMES_10PB,
            "copies": COPIES
        },
        "table": table,
        "control": control,
        "escapes": {
            "larger_page_capacity": {
                "12": escape_rows(12),
                "24": escape_rows(24)
            },
            "second_paid_probe": {
                "credited": false,
                "note": "separate escape; not a free relaxation"
            }
        }
    })
}
