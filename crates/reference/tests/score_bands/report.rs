use serde::Serialize;
use serde_json::json;
use std::fs;
use std::path::Path;

use super::check::MatrixStats;
use super::format::{BuildStats, Meta, OpenStats};
use super::manifest::Summary;
use super::negative::NegativeStats;
use super::oracle::RebuildStats;
use super::policy::PolicyStats;
use super::shortcuts::ShortcutStats;
use super::work::WorkStats;

#[derive(Clone, Debug, Default, Serialize)]
pub struct RetainedState {
    pub files: u64,
    pub bytes: u64,
    pub meta_files: u64,
    pub meta_bytes: u64,
    pub manifest_files: u64,
    pub manifest_bytes: u64,
    pub totals_files: u64,
    pub totals_bytes: u64,
    pub transaction_files: u64,
    pub transaction_bytes: u64,
    pub doc_files: u64,
    pub doc_bytes: u64,
    pub entity_files: u64,
    pub entity_bytes: u64,
    pub term_key_files: u64,
    pub term_key_bytes: u64,
    pub group_snapshot_files: u64,
    pub group_snapshot_bytes: u64,
    pub current_latest_groups: u64,
    pub current_latest_members: u64,
    pub current_all_groups: u64,
    pub current_all_members: u64,
    pub current_empty_groups: u64,
    pub largest_group: u64,
}

pub fn scan_retained(root: &Path) -> RetainedState {
    let mut state = RetainedState::default();
    walk(root, root, &mut state);
    state
}

fn walk(root: &Path, dir: &Path, state: &mut RetainedState) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("groups") {
                scan_group_dirs(&path, state);
            }
            walk(root, &path, state);
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let bytes = meta.len();
        state.files += 1;
        state.bytes += bytes;
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let mut comps = relative.components();
        let top = comps
            .next()
            .and_then(|c| c.as_os_str().to_str())
            .unwrap_or("");
        match top {
            "meta.json" => {
                state.meta_files += 1;
                state.meta_bytes += bytes;
            }
            "manifest.jsonl" => {
                state.manifest_files += 1;
                state.manifest_bytes += bytes;
            }
            "totals" => {
                state.totals_files += 1;
                state.totals_bytes += bytes;
            }
            "transactions" => {
                state.transaction_files += 1;
                state.transaction_bytes += bytes;
            }
            "docs" => {
                state.doc_files += 1;
                state.doc_bytes += bytes;
            }
            "entities" => {
                state.entity_files += 1;
                state.entity_bytes += bytes;
            }
            "terms" => {
                if path.file_name().and_then(|n| n.to_str()) == Some("keys.jsonl") {
                    state.term_key_files += 1;
                    state.term_key_bytes += bytes;
                } else if relative.components().any(|c| c.as_os_str() == "groups") {
                    state.group_snapshot_files += 1;
                    state.group_snapshot_bytes += bytes;
                }
            }
            _ => {}
        }
    }
}

fn scan_group_dirs(groups: &Path, state: &mut RetainedState) {
    let Ok(entries) = fs::read_dir(groups) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
            continue;
        };
        let Ok(versions) = fs::read_dir(&dir) else {
            continue;
        };
        let mut snapshots: Vec<(u64, std::path::PathBuf)> = Vec::new();
        for version in versions.flatten() {
            let path = version.path();
            let Some(file) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(rest) = file.strip_prefix('v') else {
                continue;
            };
            let Some(number) = rest.strip_suffix(".jsonl") else {
                continue;
            };
            if let Ok(cut) = number.parse::<u64>() {
                snapshots.push((cut, path));
            }
        }
        snapshots.sort_by_key(|(cut, _)| *cut);
        let Some((_, latest)) = snapshots.last() else {
            continue;
        };
        let count = fs::read_to_string(latest)
            .ok()
            .and_then(|raw| raw.lines().next().map(str::to_owned))
            .and_then(|line| serde_json::from_str::<super::format::GroupHeader>(&line).ok())
            .map(|header| header.count)
            .unwrap_or(0);
        if count == 0 {
            state.current_empty_groups += 1;
        }
        state.largest_group = state.largest_group.max(count);
        if name.starts_with("latest_") {
            state.current_latest_groups += 1;
            state.current_latest_members += count;
        } else if name.starts_with("all_") {
            state.current_all_groups += 1;
            state.current_all_members += count;
        }
    }
}

pub struct ReportInput<'a> {
    pub protocol_sha256: &'a str,
    pub prefix_build: &'a BuildStats,
    pub extension_build: &'a BuildStats,
    pub late_build: &'a BuildStats,
    pub open: &'a OpenStats,
    pub retained: &'a RetainedState,
    pub manifest: &'a Summary,
    pub meta: &'a Meta,
    pub matrix: &'a MatrixStats,
    pub work: &'a WorkStats,
    pub policy: &'a PolicyStats,
    pub shortcuts: &'a ShortcutStats,
    pub negative: &'a NegativeStats,
    pub suffix_rebuild: &'a RebuildStats,
    pub transactions: usize,
    pub events: u64,
    pub reopen_equal: bool,
    pub late_pin_matches: bool,
    pub late_extended_matches: bool,
    pub coverage_refused_before_late: bool,
}

pub fn emit(input: &ReportInput<'_>) {
    let hidden_work = json!({
        "candidate_copy_loaded": false,
        "store_calls_in_query": 0,
        "single_term_transaction_scans": 0,
        "denied_tail_can_require_all_members": true,
        "term_keys_and_publication_comparisons_outside_examined_cap": true,
        "full_enumeration_control_enumerates_all_members": true,
        "policy_entity_scan_charged": true,
        "multi_term_exact_fallback_charged": true,
        "empty_groups_charged": true,
        "pinned_snapshots_retained": true,
        "manifest_full_rewrites": 0,
        "manifest_append_only": true,
        "read_dir_selection": false,
        "group_bytes_reverified_per_query": false,
        "cold_group_bytes_verified": true,
        "bufreader_readahead_charged": false
    });
    let report = json!({
        "schema": "qoredb-reference/score-bands/v1",
        "protocol_sha256": input.protocol_sha256,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "prefix_transactions": 3,
        "extension_transactions": 62,
        "late_transactions": 1,
        "transactions": input.transactions,
        "events": input.events,
        "prefix_build": input.prefix_build,
        "extension_build": input.extension_build,
        "late_build": input.late_build,
        "startup": input.open,
        "metadata": {
            "model": {
                "schema": input.meta.schema,
                "start": input.meta.start,
                "through": input.meta.through,
                "terms": input.meta.terms.len()
            },
            "manifest": input.manifest,
            "retained_state": input.retained
        },
        "work_semantics": {
            "model_examined": "groups_enumerated+members_parsed+docs_read+policy_versions+fallback_versions",
            "members_parsed": "member lines parsed; includes skipped denied and cursor-skipped members",
            "bytes_read": "logical bytes of headers, parsed member lines and whole files; BufReader readahead is not counted",
            "native_store_examined": "Store native examined counter",
            "equivalent": false
        },
        "matrix": input.matrix,
        "work": input.work,
        "policy_change": input.policy,
        "shortcuts": input.shortcuts,
        "refusals": input.negative,
        "rank_bridge_suffix_rebuild_control": input.suffix_rebuild,
        "controls": {
            "ordinary_covered_store": true,
            "ordinary_authority_scan": true,
            "independent_logical_rerank": true,
            "branches_style_selection_replay": true,
            "equally_grouped_full_enumeration": true
        },
        "hidden_work": hidden_work,
        "growth": {
            "manifest_files": input.retained.manifest_files,
            "manifest_bytes": input.retained.manifest_bytes,
            "per_cut_totals": input.retained.totals_files,
            "per_transaction_log": input.retained.transaction_files,
            "doc_files": input.retained.doc_files,
            "entity_history_files": input.retained.entity_files,
            "term_key_files": input.retained.term_key_files,
            "group_snapshot_files": input.retained.group_snapshot_files,
            "retained_bytes": input.retained.bytes
        },
        "reopen": {"equal": input.reopen_equal},
        "late_publication": {
            "coverage_refused_before_update": input.coverage_refused_before_late,
            "pin_after_publication_matches": input.late_pin_matches,
            "extended_cut_matches": input.late_extended_matches
        },
        "cross_group_tie": {
            "equal": input.matrix.cross_group_tie_equal,
            "ordered": input.matrix.cross_group_tie_ordered
        }
    });
    println!("\nQOREDB_SCORE_BANDS {report}");
}
