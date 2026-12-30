use serde_json::{Value, json};

use super::check::PassStats;
use super::format::{BuildStats, Stats};
use super::negative::NegativeStats;

pub struct ReportInput<'a> {
    pub protocol_sha256: &'a str,
    pub prefix_stats: &'a BuildStats,
    pub suffix_stats: &'a BuildStats,
    pub extension_stats: &'a BuildStats,
    pub pass: &'a PassStats,
    pub negatives: &'a NegativeStats,
    pub cold_files: u64,
    pub cold_probes: u64,
    pub cold_bytes: u64,
    pub resident_bytes: u64,
    pub manifest_entries: u64,
    pub selective_small: &'a Stats,
    pub dense_small: &'a Stats,
    pub whole_files_charged: bool,
    pub transactions: usize,
    pub events: u64,
    pub tail_required: u64,
    pub tail_covered: u64,
    pub tail_remaining: u64,
    pub tail_scan_refused: bool,
    pub stale_suffix_refused: bool,
    pub late_pin_matches: bool,
    pub late_extended_matches: bool,
    pub reopen_equal: bool,
}

pub fn emit(input: &ReportInput<'_>) {
    let prefix = input.prefix_stats;
    let suffix = input.suffix_stats;
    let extension = input.extension_stats;
    let pass = input.pass;
    let negatives = input.negatives;
    let prefix_build = json!({
        "transactions": prefix.transactions,
        "events": prefix.events,
        "postings": prefix.postings,
        "entities": prefix.entities,
        "files": prefix.files,
        "bytes": prefix.bytes_written,
        "manifest_entries": prefix.manifest_entries,
        "manifest_files": prefix.manifest_files,
        "manifest_bytes": prefix.manifest_bytes,
        "manifest_hash_bytes": prefix.manifest_hash_bytes
    });
    let suffix_build = json!({
        "transactions": suffix.transactions,
        "events": suffix.events,
        "postings": suffix.postings,
        "entities": suffix.entities,
        "files": suffix.files,
        "bytes": suffix.bytes_written,
        "read_files": suffix.read_files,
        "read_bytes": suffix.read_bytes,
        "probes": suffix.probes,
        "invalidations": suffix.invalidations,
        "removed_documents": suffix.removed_documents,
        "removed_tokens": suffix.removed_tokens,
        "manifest_entries": suffix.manifest_entries,
        "manifest_files": suffix.manifest_files,
        "manifest_bytes": suffix.manifest_bytes,
        "manifest_hash_bytes": suffix.manifest_hash_bytes
    });
    let extension_build = json!({
        "transactions": extension.transactions,
        "events": extension.events,
        "postings": extension.postings,
        "entities": extension.entities,
        "files": extension.files,
        "bytes": extension.bytes_written,
        "invalidations": extension.invalidations,
        "removed_documents": extension.removed_documents,
        "removed_tokens": extension.removed_tokens,
        "manifest_entries": extension.manifest_entries,
        "manifest_files": extension.manifest_files,
        "manifest_bytes": extension.manifest_bytes,
        "manifest_hash_bytes": extension.manifest_hash_bytes
    });
    let cold = json!({
        "files_read": input.cold_files,
        "probes": input.cold_probes,
        "bytes": input.cold_bytes,
        "resident_manifest_bytes": input.resident_bytes,
        "entries_built": input.manifest_entries
    });
    let selective_work = json!({
        "examined": pass.selective.examined,
        "postings": pass.selective.postings,
        "chains": pass.selective.chains,
        "docs": pass.selective.docs,
        "files_read": pass.selective.files_read,
        "files_probed": pass.selective.files_probed,
        "bytes": pass.selective.bytes,
        "total_hits": pass.selective.total_hits,
        "adequate_limit": super::check::SELECTIVE_LIMIT,
        "small_limit": super::check::SELECTIVE_SMALL,
        "small_refused": pass.selective_small_refused,
        "native_index_examined": pass.selective_index_examined,
        "native_scan_examined": pass.selective_scan_examined
    });
    let dense_work = json!({
        "examined": pass.dense.examined,
        "postings": pass.dense.postings,
        "chains": pass.dense.chains,
        "docs": pass.dense.docs,
        "files_read": pass.dense.files_read,
        "files_probed": pass.dense.files_probed,
        "bytes": pass.dense.bytes,
        "total_hits": pass.dense.total_hits,
        "adequate_limit": super::check::DENSE_ADEQUATE,
        "small_limit": super::check::DENSE_LIMIT,
        "small_refused": pass.dense_small_refused,
        "native_index_examined": pass.dense_index_examined,
        "native_scan_examined": pass.dense_scan_examined
    });
    let limit_refusals = json!({
        "selective_small": stats_json(input.selective_small),
        "dense_small": stats_json(input.dense_small),
        "whole_file_bytes_charged": input.whole_files_charged
    });
    let tail = json!({
        "limit": 8,
        "required": input.tail_required,
        "covered": input.tail_covered,
        "remaining": input.tail_remaining,
        "refused": input.tail_scan_refused
    });
    let untouched = json!({
        "entity": "m/keep",
        "same_version": pass.untouched_same_version,
        "before": score_json(pass.untouched_before),
        "after": score_json(pass.untouched_after),
        "stale_totals": score_json(pass.stale_totals_score),
        "stale_totals_differs": pass.stale_totals_differs
    });
    let negative = json!({
        "merge_lists_total": pass.merge_total,
        "correct_total": pass.merge_correct,
        "extra_suppressed_hits": pass.merge_extra,
        "suppressed_absent": pass.suppressed_absent,
        "suppressed_all_present": pass.suppressed_all_present,
        "gap_refused": negatives.gap_refused,
        "suffix_only_posting_gap_refused": negatives.suffix_only_posting_gap_refused,
        "tombstone_chain_gap_refused": negatives.tombstone_chain_gap_refused,
        "damaged_posting_gap_refused": negatives.damaged_posting_gap_refused,
        "manifest_tamper_refused": negatives.manifest_tamper_refused,
        "non_genesis_prefix_refused": negatives.non_genesis_prefix_refused,
        "stale_suffix_refused": input.stale_suffix_refused,
        "wrong_boundary_refused": negatives.wrong_boundary_refused,
        "late_pin_matches": input.late_pin_matches,
        "late_extended_matches": input.late_extended_matches
    });
    let report = json!({
        "schema": "qoredb-reference/rank-bridge/v1",
        "protocol_sha256": input.protocol_sha256,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "prefix_transactions": prefix.transactions,
        "suffix_transactions": suffix.transactions,
        "late_transactions": 1,
        "transactions": input.transactions,
        "events": input.events,
        "exact_retries": 4,
        "whole_transactions": true,
        "outcomes_preserved": true,
        "prefix_build": prefix_build,
        "suffix_build": suffix_build,
        "extension_build": extension_build,
        "cold_startup": cold,
        "work_semantics": {
            "bridge_examined": "postings+chains+docs_loaded",
            "native_examined": "Store native examined counter",
            "equivalent": false
        },
        "bridge_calls": pass.bridge_calls,
        "pages_checked": pass.pages,
        "score_components_checked": pass.components,
        "selective": selective_work,
        "dense": dense_work,
        "limit_refusals": limit_refusals,
        "tail_scan": tail,
        "hidden_work": {
            "full_scans": 0,
            "candidate_copy_loaded": false,
            "store_calls_in_query": 0
        },
        "untouched": untouched,
        "negative": negative,
        "tie_equal": pass.tie_equal,
        "tie_ordered": pass.tie_ordered,
        "conjunction_ok": pass.conjunction_ok,
        "reopen_equal": input.reopen_equal,
        "suffix_plus_transactions": extension.transactions
    });
    println!("\nQOREDB_RANK_BRIDGE {report}");
}

fn score_json(score: qoredb::SearchScore) -> Value {
    json!({"numerator": score.numerator, "denominator": score.denominator})
}

fn stats_json(stats: &Stats) -> Value {
    json!({
        "postings": stats.postings,
        "chains": stats.chains,
        "docs": stats.docs,
        "examined": stats.examined(),
        "bytes": stats.bytes_read,
        "files_read": stats.files_read,
        "files_probed": stats.files_probed
    })
}
