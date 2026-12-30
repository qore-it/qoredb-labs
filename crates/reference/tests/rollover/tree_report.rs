//! Persistent radix selector growth, bounded lookup, relocation and evidence.

use super::directory::{DOMAIN, RUN_SIZE, Refusal, Token};
use super::format::Format;
use super::replay::{check_pages, scan_json};
use super::support::{
    TreeChecks, data_bytes, early_pin, early_token, expected_view, flat_selector_bytes,
    segment_records, to_unit_desc, tree_checkpoint, tree_records,
};
use super::tree::{RADIX, TreeWork};
use super::tree_ops::{
    TreeStore, create_tree, retire_unit, seal_unit, stage_put, try_commit, write_staged_root,
};
use serde_json::{Value, json};
use std::fs;

pub fn build() -> Value {
    let all = tree_records();
    assert_eq!(all.len(), 771);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut checks = TreeChecks::default();
    let mut growth_work = TreeWork::default();
    let mut fault_work = TreeWork::default();
    let mut query_work = TreeWork::default();
    let mut growth = Vec::new();
    let mut flat_entries = Vec::new();
    let mut level_ups: Vec<Value> = Vec::new();
    let mut flat_cumulative = 0u64;
    let mut full_unit_rewrite_cumulative = 0u64;
    let mut interrupted_add = json!(null);

    let mut create_work = TreeWork::default();
    let (meta0, entry0) = create_tree(
        root,
        DOMAIN,
        Format::V1,
        "tunits/u-0000.v1",
        &segment_records(&all, 0),
        &mut create_work,
    )
    .unwrap();
    flat_entries.push(to_unit_desc(&entry0));
    growth_work.add(&create_work);
    flat_cumulative += flat_selector_bytes(&flat_entries, meta0.revision);
    full_unit_rewrite_cumulative += data_bytes(&flat_entries);
    let (row, row_work) = tree_checkpoint(root, &all, 0, &flat_entries, &growth_work, &mut checks);
    growth.push(row);
    query_work.add(&row_work);
    let mut meta = meta0;
    let original_reader = TreeStore::open(root, DOMAIN, &mut query_work).unwrap();
    assert_eq!(
        original_reader
            .read_record(super::codec::Ordinal::ZERO, &mut query_work)
            .unwrap()
            .as_ref(),
        Some(&all[0])
    );
    let saved_token = early_token().encode();
    let saved_pin = early_pin();
    drop(original_reader);

    for segment in 1..=256u128 {
        let path = format!("tunits/u-{segment:04}.v2");
        let slice = segment_records(&all, segment);
        let mut add_work = TreeWork::default();
        let entry = seal_unit(
            root,
            DOMAIN,
            super::codec::Ordinal(segment),
            Format::V2,
            &path,
            &slice,
            &mut add_work,
        )
        .unwrap();
        flat_entries.push(to_unit_desc(&entry));
        let candidate = stage_put(root, DOMAIN, &meta, entry, &mut add_work).unwrap();
        if segment == 32 {
            let prior_revision = meta.revision;
            let prior_root_path = meta.root_path.clone();
            write_staged_root(root, DOMAIN, &candidate, &mut add_work).unwrap();
            let mut recover_work = TreeWork::default();
            let old_store = TreeStore::open(root, DOMAIN, &mut recover_work).unwrap();
            assert_eq!(old_store.meta.revision, prior_revision);
            assert_eq!(old_store.meta.segments, 32);
            assert_eq!(old_store.meta.root_path, prior_root_path);
            let last = old_store
                .read_record(
                    super::codec::Ordinal((meta.records - 1).into()),
                    &mut recover_work,
                )
                .unwrap()
                .unwrap();
            assert_eq!(last, all[meta.records as usize - 1]);
            checks.interrupted_adds += 1;
            checks.unselected_not_adopted += 1;
            checks.restarts += 1;
            query_work.add(&recover_work);
            interrupted_add = json!({
                "segment": 32,
                "prior_revision": prior_revision,
                "staged_revision": candidate.revision,
                "prior_root_path": prior_root_path,
                "recovered_from_prior_root_only": true,
                "staged_root_bytes": add_work.staged_root_bytes_written
            });
        }
        if candidate.height > meta.height {
            level_ups.push(json!({
                "second_segment": segment,
                "height": candidate.height,
                "units": candidate.segments
            }));
        }
        try_commit(
            root,
            DOMAIN,
            &candidate,
            super::codec::Ordinal(segment),
            &slice,
            &mut add_work,
        )
        .unwrap();
        meta = candidate;
        growth_work.add(&add_work);
        flat_cumulative += flat_selector_bytes(&flat_entries, meta.revision);
        full_unit_rewrite_cumulative += data_bytes(&flat_entries);
        if matches!(segment, 4 | 16 | 32 | 64 | 128 | 256) {
            let (row, row_work) = tree_checkpoint(
                root,
                &all,
                segment as u64,
                &flat_entries,
                &growth_work,
                &mut checks,
            );
            growth.push(row);
            query_work.add(&row_work);
        }
    }
    assert_eq!((meta.segments, meta.records, meta.height), (257, 771, 5));
    assert_eq!(level_ups.len(), 4);

    let original_segment = segment_records(&all, 0);
    let mut tampered = original_segment.clone();
    tampered[0].members[0].value = "tampered".to_owned();
    let tamper_prior_revision = meta.revision;
    let mut tamper_work = TreeWork::default();
    let tamper_entry = seal_unit(
        root,
        DOMAIN,
        super::codec::Ordinal(0),
        Format::V2,
        "tunits/tampered/u-0000.v2",
        &tampered,
        &mut tamper_work,
    )
    .unwrap();
    let tamper_candidate = stage_put(root, DOMAIN, &meta, tamper_entry, &mut tamper_work).unwrap();
    let tamper_revision = tamper_candidate.revision;
    assert!(matches!(
        try_commit(
            root,
            DOMAIN,
            &tamper_candidate,
            super::codec::Ordinal(0),
            &original_segment,
            &mut tamper_work
        ),
        Err(Refusal::ContentMismatch)
    ));
    checks.failed_switches += 1;
    checks.tampered_fresh_digest_refusals += 1;
    let mut check_work = TreeWork::default();
    let check_store = TreeStore::open(root, DOMAIN, &mut check_work).unwrap();
    assert_eq!(check_store.meta.revision, tamper_prior_revision);
    assert_eq!(check_store.meta.segments, 257);
    assert_eq!(
        check_store
            .read_record(super::codec::Ordinal(0), &mut check_work)
            .unwrap()
            .unwrap(),
        all[0]
    );
    checks.restarts += 1;
    fault_work.add(&tamper_work);
    query_work.add(&check_work);

    let reloc_prior_revision = meta.revision;
    let moved_path = "tunits/moved/u-0000.v2";
    let mut reloc_work = TreeWork::default();
    let moved_entry = seal_unit(
        root,
        DOMAIN,
        super::codec::Ordinal(0),
        Format::V2,
        moved_path,
        &original_segment,
        &mut reloc_work,
    )
    .unwrap();
    let reloc_candidate = stage_put(root, DOMAIN, &meta, moved_entry, &mut reloc_work).unwrap();
    assert_eq!(reloc_candidate.height, meta.height);
    let reloc_revision = reloc_candidate.revision;
    write_staged_root(root, DOMAIN, &reloc_candidate, &mut reloc_work).unwrap();

    let mut before_work = TreeWork::default();
    let before_store = TreeStore::open(root, DOMAIN, &mut before_work).unwrap();
    assert_eq!(before_store.meta.revision, reloc_prior_revision);
    assert_eq!(before_store.meta.root_path, meta.root_path);
    assert_eq!(
        before_store
            .view_through(&early_pin(), &mut before_work)
            .unwrap(),
        expected_view(&all, 2)
    );
    assert_eq!(
        before_store
            .read_record(super::codec::Ordinal(0), &mut before_work)
            .unwrap()
            .unwrap(),
        all[0]
    );
    checks.interrupted_replacements_before += 1;
    checks.unselected_not_adopted += 1;
    checks.pin_checks += 1;
    checks.restarts += 1;
    query_work.add(&before_work);

    try_commit(
        root,
        DOMAIN,
        &reloc_candidate,
        super::codec::Ordinal(0),
        &original_segment,
        &mut reloc_work,
    )
    .unwrap();
    let mut after_work = TreeWork::default();
    let after_store = TreeStore::open(root, DOMAIN, &mut after_work).unwrap();
    assert_eq!(after_store.meta.revision, reloc_revision);
    let (moved_leaf, moved_records) = after_store
        .segment(super::codec::Ordinal(0), &mut after_work)
        .unwrap();
    assert_eq!(moved_leaf.path, moved_path);
    assert_eq!(moved_leaf.format, Format::V2);
    assert_eq!(moved_records, original_segment);
    assert!(root.join("tunits/u-0000.v1").exists());
    assert_eq!(
        after_store
            .view_through(&early_pin(), &mut after_work)
            .unwrap(),
        expected_view(&all, 2)
    );
    checks.interrupted_replacements_after += 1;
    checks.pin_checks += 1;
    checks.restarts += 1;
    query_work.add(&after_work);

    let mut retire_work = TreeWork::default();
    retire_unit(root, "tunits/u-0000.v1", &mut retire_work).unwrap();
    assert!(!root.join("tunits/u-0000.v1").exists());
    checks.retired_units += retire_work.retirements;
    fault_work.add(&reloc_work);
    fault_work.add(&retire_work);
    meta = reloc_candidate;

    let mut final_work = TreeWork::default();
    let final_store = TreeStore::open(root, DOMAIN, &mut final_work).unwrap();
    assert_eq!(final_store.meta.revision, meta.revision);
    assert_eq!(
        final_store
            .view_through(&saved_pin, &mut final_work)
            .unwrap(),
        expected_view(&all, 2)
    );
    let replay = check_pages(&final_store, &saved_token, &all, &mut final_work);
    checks.pin_checks += 1;
    checks.cursor_replays += 1;
    checks.relocated_original_pin_cursor_checks += 2;
    checks.restarts += 1;
    query_work.add(&final_work);

    let mut stale_work = TreeWork::default();
    let stale = Token {
        domain: DOMAIN.to_owned(),
        next_seq: super::codec::Ordinal(final_store.head().0 + 1),
    };
    assert!(matches!(
        final_store.resume(&stale, &mut stale_work),
        Err(Refusal::StaleToken)
    ));
    let caught = Token {
        domain: DOMAIN.to_owned(),
        next_seq: final_store.head(),
    };
    let (empty, next) = final_store.resume(&caught, &mut stale_work).unwrap();
    assert!(empty.is_empty());
    assert_eq!(next.next_seq, final_store.head());
    checks.stale_token_refusals += 1;
    checks.caught_up_tokens += 1;
    query_work.add(&stale_work);

    let moved_bytes = fs::read(root.join(moved_path)).unwrap();
    fs::remove_file(root.join(moved_path)).unwrap();
    let mut missing_work = TreeWork::default();
    let missing_store = TreeStore::open(root, DOMAIN, &mut missing_work).unwrap();
    assert!(matches!(
        missing_store.read_record(super::codec::Ordinal(0), &mut missing_work),
        Err(Refusal::MissingSelectedFile(ref path)) if path == moved_path
    ));
    fs::write(root.join(moved_path), &moved_bytes).unwrap();
    checks.missing_selected_refusals += 1;
    query_work.add(&missing_work);

    let last_unit = "tunits/u-0255.v2";
    let last_bytes = fs::read(root.join(last_unit)).unwrap();
    let mut corrupt = last_bytes.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0x01;
    fs::write(root.join(last_unit), &corrupt).unwrap();
    let mut corrupt_work = TreeWork::default();
    let corrupt_store = TreeStore::open(root, DOMAIN, &mut corrupt_work).unwrap();
    assert!(matches!(
        corrupt_store.read_record(super::codec::Ordinal(765), &mut corrupt_work),
        Err(Refusal::DigestMismatch)
    ));
    fs::write(root.join(last_unit), &last_bytes).unwrap();
    checks.corrupt_selected_refusals += 1;
    query_work.add(&corrupt_work);

    let mut foreign_work = TreeWork::default();
    assert!(matches!(
        TreeStore::open(root, "foreign-domain", &mut foreign_work),
        Err(Refusal::WrongDomain)
    ));
    checks.foreign_domain_refusals += 1;
    query_work.add(&foreign_work);

    let mut early_work = TreeWork::default();
    let early_store = TreeStore::open(root, DOMAIN, &mut early_work).unwrap();
    assert_eq!(
        early_store
            .lookup_request("req-0000", "create-a-base", &mut early_work)
            .unwrap(),
        all[0]
    );
    checks.exact_request_retries += 1;
    query_work.add(&early_work);
    let early_scan = scan_json(&early_work);

    let mut changed_work = TreeWork::default();
    let changed_store = TreeStore::open(root, DOMAIN, &mut changed_work).unwrap();
    assert_eq!(
        changed_store.lookup_request("req-0000", "create-a-wrong", &mut changed_work),
        Err(Refusal::ChangedIntent("req-0000".to_owned()))
    );
    checks.changed_intent_refusals += 1;
    query_work.add(&changed_work);
    let changed_scan = scan_json(&changed_work);

    let mut retry_work = TreeWork::default();
    let retry_store = TreeStore::open(root, DOMAIN, &mut retry_work).unwrap();
    let last_record = &all[all.len() - 1];
    let found = retry_store
        .lookup_request(&last_record.request, &last_record.intent, &mut retry_work)
        .unwrap();
    assert_eq!(found, *last_record);
    checks.exact_request_retries += 1;
    query_work.add(&retry_work);
    let retry_scan = scan_json(&retry_work);

    let tree_metadata_bytes = growth_work.node_bytes_written
        + growth_work.root_bytes_written
        + growth_work.staged_root_bytes_written;
    let tree_growth_bytes = tree_metadata_bytes + growth_work.unit_bytes_written;
    let full_rewrite_bytes = flat_cumulative + full_unit_rewrite_cumulative;
    let final_row = growth.last().unwrap();
    let cold_root_final = final_row["cold_root_bytes"].as_u64().unwrap();
    let flat_final = final_row["flat_selector_bytes"].as_u64().unwrap();
    let path_pages_final = final_row["first_node_reads"].as_u64().unwrap();
    let mut total_work = TreeWork::default();
    total_work.add(&growth_work);
    total_work.add(&fault_work);
    total_work.add(&query_work);
    let all_written = total_work.node_bytes_written
        + total_work.root_bytes_written
        + total_work.staged_root_bytes_written
        + total_work.unit_bytes_written;
    let comparison = json!({
        "tree_selector_metadata_bytes_cumulative": tree_metadata_bytes,
        "tree_unit_bytes_cumulative": growth_work.unit_bytes_written,
        "tree_growth_bytes_written": tree_growth_bytes,
        "flat_selector_full_rewrite_bytes_cumulative": flat_cumulative,
        "full_unit_rewrite_bytes_cumulative": full_unit_rewrite_cumulative,
        "flat_plus_full_unit_rewrite_bytes": full_rewrite_bytes,
        "growth_savings_bytes": full_rewrite_bytes.saturating_sub(tree_growth_bytes),
        "selector_bytes_saved_vs_flat": flat_cumulative.saturating_sub(tree_metadata_bytes),
        "unit_bytes_saved_vs_full_rewrite": full_unit_rewrite_cumulative.saturating_sub(growth_work.unit_bytes_written),
        "scenario_all_bytes_written": all_written,
        "scenario_all_metadata_bytes_written": total_work.node_bytes_written + total_work.root_bytes_written + total_work.staged_root_bytes_written,
        "staged_unselected_root_bytes": growth_work.staged_root_bytes_written + fault_work.staged_root_bytes_written,
        "cold_root_bytes_final": cold_root_final,
        "flat_selector_bytes_final": flat_final,
        "flat_control_units": 4,
        "first_fixed_map_refusal_segment": 4
    });

    json!({
        "selector_kind": "persistent-radix-path-copy",
        "radix": RADIX,
        "model": {
            "domain": DOMAIN,
            "records": all.len(),
            "units": meta.segments,
            "revision": meta.revision,
            "height": meta.height,
            "initial_format": "v1-text",
            "growth_formats": ["v1-text", "v2-binary"],
            "final_format": "v2-binary",
            "relocated_segment": 0,
            "relocated_path": moved_path,
            "predecessor_retired": !root.join("tunits/u-0000.v1").exists()
        },
        "checks": checks,
        "work": {
            "growth": growth_work,
            "faults_and_relocation": fault_work,
            "queries": query_work,
            "total": total_work
        },
        "growth": growth,
        "root_level_increases": level_ups,
        "interrupts": {
            "add": interrupted_add,
            "replacement": {
                "segment": 0,
                "prior_revision": reloc_prior_revision,
                "staged_revision": reloc_revision,
                "prior_root_only_recovered": true,
                "after_switch_before_retire": true,
                "predecessor_retired": !root.join("tunits/u-0000.v1").exists()
            }
        },
        "relocation": {
            "segment": 0,
            "old_path": "tunits/u-0000.v1",
            "new_path": moved_path,
            "old_format": "v1-text",
            "new_format": "v2-binary",
            "original_pin_view": expected_view(&all, 2),
            "head_pin_keys": expected_view(&all, all.len()).len()
        },
        "request_scans": {
            "early_exact": early_scan,
            "early_changed_intent": changed_scan,
            "late_retry_scan": retry_scan
        },
        "counterexamples": {
            "tampered_fresh_digest": {
                "segment": 0,
                "encoded_fresh": true,
                "leaf_logical_digest_fresh": true,
                "result": "ContentMismatch",
                "root_revision_before": tamper_prior_revision,
                "attempted_revision": tamper_revision,
                "root_revision_after": tamper_prior_revision,
                "root_unchanged": true
            },
            "fixed_map": {
                "slots": 4,
                "first_refusal_segment": 4,
                "tree_units": meta.segments
            }
        },
        "comparison": comparison,
        "replay":replay,
        "limits": {
            "ordinal_bits": 128,
            "run_size": RUN_SIZE,
            "bounded_path_pages_final": path_pages_final,
            "root_page_bytes_final": cold_root_final,
            "old_path_copied_nodes_retained": "unreachable old node pages remain on disk until separately collected",
            "retry_scan": retry_scan.clone(),
            "binding": "nodes bind domain,level,prefix; leaves bind segment,format,file digest and logical digest; candidate switch compares original logical records",
            "cold_reopen": "reads only tree/root; first and last lookups read root plus bounded path and addressed unit",
            "scope": "synthetic file model; no hardware timing, qualification or deployment claim"
        }
    })
}
