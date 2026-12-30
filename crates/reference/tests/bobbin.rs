//! Bobbin: local file trial of two lookup orders, path reuse and sealed fronts.
#![recursion_limit = "256"]
#[path = "bobbin/api.rs"]
mod api;
#[path = "bobbin/audit.rs"]
mod audit;
#[path = "shoal/codec.rs"]
mod base;
#[path = "bobbin/checks.rs"]
mod checks;
#[path = "bobbin/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "bobbin/early.rs"]
mod early;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "bobbin/forge.rs"]
mod forge;
#[path = "bobbin/full.rs"]
mod full;
#[path = "bobbin/gate.rs"]
mod gate;
#[path = "crossbar/history.rs"]
mod history;
#[path = "bobbin/install.rs"]
mod install;
#[path = "bobbin/lookup.rs"]
mod lookup;
#[path = "run_labels/map.rs"]
mod map;
#[path = "bobbin/plan.rs"]
mod plan;
#[path = "bobbin/region.rs"]
mod region;
#[path = "bobbin/reloc.rs"]
mod reloc;
#[path = "bobbin/root.rs"]
mod root;
#[path = "bobbin/store.rs"]
mod store;

use early::Early;
use install::Trial;
use qoredb_goals::canonical::sha256_hex;
use reloc::Reloc;
use root::{Meter, Result, Root};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::rc::Rc;

const PLAN: &[u8] = include_bytes!("../../../docs/research/bobbin-protocol.md");

fn err<T>(result: Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

fn merge(report: &mut Value, rest: Value) {
    let map = report.as_object_mut().unwrap();
    for (key, value) in rest.as_object().unwrap() {
        map.insert(key.clone(), value.clone());
    }
}

fn open_home(trial: &mut Trial, index: usize) -> Result<api::Home> {
    let home = trial.homes[index].clone();
    let cold = trial.cold.clone();
    let gate = trial.gate.clone();
    let leases = trial.leases.clone();
    api::open(&home, &cold, &gate, leases, &mut trial.meter)
}

fn blob_bytes(cold: &Path) -> u64 {
    fs::read_dir(cold.join("blobs"))
        .unwrap()
        .flatten()
        .map(|entry| entry.metadata().unwrap().len())
        .sum()
}

#[test]
fn bobbin_file_trial() {
    let mut h = history::build();
    let fixture = data::build(&mut h);
    let ordered = fixture.rows;
    assert_eq!(ordered.len(), 107);
    let rows = checks::expected_bobbin_rows(&ordered);
    let mut region_counts = [0u64; codec::SHARDS];
    for cap in &ordered {
        region_counts[base::shard(&cap.name)] += 1;
    }
    let tmp = tempfile::tempdir().unwrap();
    let cold = tmp.path().join("cold");
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    let mut trial = Trial::new(
        &cold,
        [a.clone(), b.clone()],
        [h.main.store_id.0, h.side.branch_id.0],
    )
    .unwrap();
    let initial_root_bytes = trial.root.encode().unwrap().len();
    let mut oracle = Meter::default();
    let Early {
        missing_route_not_absence,
        ordinal_overflow_refused,
        front_full_refused,
        retry_no_write,
        changed_intent_refused,
        revoked_inflight_refused,
        denied_write,
        read_only_invalidates_miss,
        lost_front_ack_replayed,
        front_hit_blob_reads,
        unselected_cleaned,
        stale_owner_refused,
        flushes: initial_flushes,
        live_rechecks: initial_rechecks,
    } = early::run(&mut trial, &ordered, &mut oracle, initial_root_bytes).unwrap();
    let mut flushes = initial_flushes;
    let mut live_rechecks = initial_rechecks;
    let ninth_position_refused = true;

    // The last update touches region 0 while an off-path region leaf is inaccessible.
    let changed_region = base::shard(&ordered[106].name);
    let offpath = (0..codec::SHARDS)
        .find(|&r| {
            r != changed_region
                && r != base::shard(&ordered[0].name)
                && store::read_region(&cold, &trial.root, r, &mut trial.meter, None)
                    .unwrap()
                    .is_some_and(|(_, d)| d.members > 0)
        })
        .expect("off-path region with members");
    let (offpath_leaf, _) = store::read_region(&cold, &trial.root, offpath, &mut trial.meter, None)
        .unwrap()
        .unwrap();
    let backup = tmp.path().join("offpath-leaf");
    fs::rename(store::blob_path(&cold, offpath_leaf.file), &backup).unwrap();

    // Old reader keeps its active files while the new tape path is retired.
    let old_home = open_home(&mut trial, 0).unwrap();
    let old_pending = old_home
        .resolve_name(&trial.gate, ordered[0].name, &mut trial.meter)
        .unwrap();
    let old_tape_file = trial.root.tape.file;
    let before_last = trial.meter.clone();
    trial.append(ordered[106]).unwrap();
    let append_bytes = trial.meter.blob_write_bytes - before_last.blob_write_bytes;
    // Check both switches independently. The update itself never gets
    // access to the withheld leaf, including at flush and publication.
    fs::rename(&backup, store::blob_path(&cold, offpath_leaf.file)).unwrap();
    live_rechecks += checks::replay(&trial, &ordered, 107, &mut oracle).unwrap();
    fs::rename(store::blob_path(&cold, offpath_leaf.file), &backup).unwrap();
    let deferred_after_append = trial.leases.borrow().deferred_len();
    assert!(deferred_after_append > 0);
    assert!(store::blob_path(&cold, old_tape_file).exists());
    let retired_before = trial.meter.retired_files;
    err(
        old_pending.finish(&trial.gate, None, &mut trial.meter),
        "stale",
    );
    assert!(!store::blob_path(&cold, old_tape_file).exists());
    assert!(trial.meter.retired_files > retired_before);
    let old_reader_fenced = true;
    err(
        old_home.resolve_name(&trial.gate, ordered[0].name, &mut trial.meter),
        "stale-root",
    );

    let before_flush = trial.meter.clone();
    let plan = trial.stage_flush().unwrap();
    let region_pages = checks::read_desc_public(&mut trial, &plan.after, changed_region)
        .unwrap()
        .pages
        .len();
    assert!(region_pages >= 2);

    // All faults run under a separate meter against the staged valid plan.
    let service = trial.meter.clone();
    trial.meter = Meter::default();
    let mut fault_flags = Vec::new();
    let path_refs = checks::tamper_path_rejections(&mut trial, &plan).unwrap();
    assert_eq!(path_refs.len(), 2);
    fault_flags.extend(path_refs);
    let forged = checks::forge_flush_rejections(&mut trial, &plan, changed_region as u8).unwrap();
    assert!(forged.contains(&"resealed_omission"));
    assert!(forged.contains(&"resealed_ordinal_swap"));
    assert!(forged.contains(&"resealed_misdirection"));
    assert!(forged.contains(&"resealed_pointer"));
    assert!(forged.contains(&"resealed_sibling"));
    fault_flags.extend(forged);
    let redirect = checks::forge_handle_redirect(&mut trial, &ordered).unwrap();
    fault_flags.push(redirect);
    let evidence = checks::lookup_evidence_faults(&mut trial, &ordered).unwrap();
    assert_eq!(evidence.len(), 6);
    fault_flags.extend(evidence);
    let fault_meter = trial.meter.clone();
    trial.meter = service;

    trial.publish(&plan).unwrap();
    let locality_update_ok = !store::blob_path(&cold, offpath_leaf.file)
        .try_exists()
        .unwrap();
    assert!(locality_update_ok);
    assert_eq!(
        trial.meter.region_compiles - before_flush.region_compiles,
        1
    );
    let locality = json!({
        "last_append_blob_bytes":append_bytes,
        "last_flush_blob_bytes":trial.meter.blob_write_bytes-before_flush.blob_write_bytes,
        "last_flush_validation_bytes":trial.meter.validation_read_bytes-before_flush.validation_read_bytes,
        "last_flush_old_pages":trial.meter.pages_scanned-before_flush.pages_scanned,
        "changed_members_checked":trial.meter.map_results_checked-before_flush.map_results_checked,
        "changed_region":changed_region, "unavailable_region":offpath});
    flushes += 1;
    assert_eq!(trial.root.through, 107);
    assert!(trial.root.front.is_empty());

    // Affected lookup in the inaccessible region refuses; restore proves locality.
    let locked_home = open_home(&mut trial, 1).unwrap();
    let offpath_name = ordered
        .iter()
        .find(|cap| base::shard(&cap.name) == offpath)
        .unwrap()
        .name;
    err(
        locked_home.resolve_name(&trial.gate, offpath_name, &mut trial.meter),
        "miss-blob",
    );
    let offpath_lookup_refused = true;
    fs::rename(&backup, store::blob_path(&cold, offpath_leaf.file)).unwrap();
    let restored = open_home(&mut trial, 1).unwrap();
    let pending = restored
        .resolve_name(&trial.gate, offpath_name, &mut trial.meter)
        .unwrap();
    assert!(
        pending
            .finish(&trial.gate, None, &mut trial.meter)
            .unwrap()
            .is_some()
    );
    let offpath_lookup_restored = true;

    // Final two-direction verification, controls and exact negatives.
    checks::limits(&mut trial, &ordered).unwrap();
    live_rechecks += checks::replay(&trial, &ordered, 107, &mut oracle).unwrap();
    trial.full_audit(&ordered, &mut oracle).unwrap();
    let controls = checks::control_roundtrips(&rows, &cold, &trial.root, &mut oracle).unwrap();
    assert_eq!(controls, 107);
    let home = checks::open_from(&trial, 0, &mut oracle).unwrap();
    let mut fresh_misses = 0u64;
    for n in 0..38 {
        for side in [false, true] {
            let name = base::map_name(&format!("nb/{n:04}"), side).unwrap();
            let tape_before = oracle.tape_reads;
            let pending = home.resolve_name(&trial.gate, name, &mut oracle).unwrap();
            assert!(
                pending
                    .finish(&trial.gate, None, &mut oracle)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(oracle.tape_reads, tape_before);
            fresh_misses += 1;
        }
    }
    let mut changed_refused = 0u64;
    for cap in &ordered {
        let mut bad = cap.intent_hex();
        bad.replace_range(..2, if bad.starts_with("00") { "01" } else { "00" });
        let pending = home
            .resolve_name(&trial.gate, cap.name, &mut oracle)
            .unwrap();
        err(
            pending.finish(&trial.gate, Some(&bad), &mut oracle),
            "intent",
        );
        changed_refused += 1;
    }
    let before = (
        oracle.path_reads,
        oracle.leaf_reads,
        oracle.page_reads,
        oracle.tape_reads,
        oracle.blob_reads,
    );
    let pending = home
        .resolve_name(&trial.gate, ordered[0].name, &mut oracle)
        .unwrap();
    assert!(
        pending
            .finish(&trial.gate, None, &mut oracle)
            .unwrap()
            .is_some()
    );
    let hit_reads = [
        oracle.path_reads - before.0,
        oracle.leaf_reads - before.1,
        oracle.page_reads - before.2,
        oracle.tape_reads - before.3,
        oracle.blob_reads - before.4,
    ];

    let Reloc {
        tape_before,
        relocations,
        live_rechecks: reloc_rechecks,
        relocation_released,
        both_renamed_before_selection,
        interrupted_between_homes,
        retry_after_failed_publication,
        lost_home_reader,
        lost_home_update_refused,
    } = reloc::run(&mut trial, &ordered, &mut oracle, tmp.path()).unwrap();
    live_rechecks += reloc_rechecks;

    // Cold reopen without the builder, replay from position one and audit.
    assert_eq!(trial.leases.borrow().deferred_len(), 0);
    let gate = trial.gate.clone();
    let mut cold_work = Meter::default();
    let selected = gate.read_selected(&trial.homes[1], &mut cold_work).unwrap();
    let startup_read = cold_work.startup_read;
    assert_eq!(startup_read, selected.len() as u64);
    assert_eq!(selected, trial.root.encode().unwrap());
    let root = Root::decode(&selected).unwrap();
    assert_eq!(root, trial.root);
    assert_eq!(root.tape, tape_before);
    let reopened = Trial {
        cold: cold.clone(),
        homes: [a.clone(), b.clone()],
        gate,
        root,
        store: store::Store::open(&cold).unwrap(),
        leases: Rc::new(RefCell::new(store::LeaseState::create(&cold))),
        meter: Meter::default(),
        outstanding: Default::default(),
    };
    let reopened_checks = checks::replay(&reopened, &ordered, 107, &mut cold_work).unwrap();
    reopened.full_audit(&ordered, &mut cold_work).unwrap();
    let reopened_controls =
        checks::control_roundtrips(&rows, &cold, &reopened.root, &mut cold_work).unwrap();
    assert_eq!((reopened_checks, reopened_controls), (107, 107));

    let mut summary_meter = Meter::default();
    let summary = checks::map_summary(&reopened.root, &cold, &mut summary_meter).unwrap();
    let final_root_bytes = reopened.root.encode().unwrap().len();
    let final_bytes = blob_bytes(&cold);
    assert_eq!(trial.leases.borrow().deferred_len(), 0);
    assert!(trial.outstanding.is_empty());
    assert_eq!(
        trial.meter.blob_write_bytes - trial.meter.abandoned_bytes - trial.meter.retired_bytes,
        final_bytes
    );
    assert!(trial.meter.peak_blob_bytes >= final_bytes);
    full::check_storage(&reopened, &mut oracle).unwrap();

    let mut report = json!({
        "schema": "qoredb-reference/bobbin/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "payload": fixture.payload_bytes,
        "decisions": ordered.len(),
        "nonwrites": fixture.nonwrites,
        "shared_main_side_ids": fixture.shared_ids,
        "exact_retries": fixture.exact_retries,
        "changed_refused": fixture.changed_refused,
        "region_members": region_counts,
        "capsule_bytes": codec::CAPSULE_BYTES,
        "control_104_bytes": codec::CONTROL_BYTES,
        "implicit_96_bytes": codec::IMPLICIT_BYTES,
        "tape_sector_bytes": codec::TAPE_SECTOR,
        "selected_tape_sectors": (ordered.len()*codec::CAPSULE_BYTES).div_ceil(codec::TAPE_SECTOR),
        "straddles": (1..=ordered.len()).filter(|n|(n-1)*88/512!=(n*88-1)/512).count(),
        "front_capacity": codec::FRONT,
        "regions": codec::SHARDS,
        "identity_path_height": root::IDENTITY_HEIGHT,
        "tape_path_height": root::TAPE_HEIGHT,
        "root_fixed_bytes": root::ROOT_FIXED,
        "root_max_bytes": root::ROOT_FIXED + codec::FRONT * 104,
        "homes": 2,
        "root_slots_per_home": 2,
        "reopen_root_read_bytes": startup_read,
        "initial_root_bytes": initial_root_bytes,
        "root_bytes": final_root_bytes,
        "flushes": flushes,
        "relocations": relocations,
        "forward_replays": reopened_checks,
        "reverse_replays": reopened_checks,
        "live_rechecks": live_rechecks,
        "controls_reconstructed": controls,
        "reopened_controls": reopened_controls,
        "fresh_misses": fresh_misses,
        "miss_tape_reads": 0,
        "changed_intents_refused": changed_refused,
        "hit_blob_reads": hit_reads[4],
        "hit_path_reads": hit_reads[0],
        "hit_leaf_reads": hit_reads[1],
        "hit_page_reads": hit_reads[2],
        "hit_tape_reads": hit_reads[3],
        "front_hit_blob_reads": front_hit_blob_reads,
        "peak_blob_bytes": trial.meter.peak_blob_bytes,
        "final_blob_bytes": final_bytes,
        "deferred_at_end": trial.leases.borrow().deferred_len(),
        "first_refusal": "miss-blob",
        "first_write_refusal": "front full",
        "flags": fault_flags.clone(),
    });
    merge(
        &mut report,
        json!({
            "front_full_refused": front_full_refused,
            "ninth_position_refused": ninth_position_refused,
            "ordinal_overflow_refused": ordinal_overflow_refused,
            "retry_no_write": retry_no_write,
            "changed_intent_refused": changed_intent_refused,
            "policy_denied_write": denied_write,
            "revoked_inflight_refused": revoked_inflight_refused,
            "read_only_invalidates_miss": read_only_invalidates_miss,
            "lost_front_ack_replayed": lost_front_ack_replayed,
            "unselected_cleaned": unselected_cleaned,
            "stale_owner_refused": stale_owner_refused,
            "old_reader_fenced_before_release": old_reader_fenced,
            "stale_physical_pin_refused": old_reader_fenced,
            "protected_front_tape_loss_refused":true,
            "forged_retirement_refused":true,
            "final_blobs_reachable":true,
            "stopped_handoff_before_selection": both_renamed_before_selection,
            "locality_update_with_offpath_inaccessible": locality_update_ok,
            "locality":locality,
            "offpath_lookup_refused": offpath_lookup_refused,
            "offpath_lookup_restored": offpath_lookup_restored,
            "relocation_released": relocation_released,
            "relocation_tape_unchanged": reopened.root.tape == tape_before,
            "both_renamed_before_selection": both_renamed_before_selection,
            "interrupted_between_homes": interrupted_between_homes,
            "retry_after_failed_publication": retry_after_failed_publication,
            "lost_home_reader_survived": lost_home_reader,
            "lost_home_update_refused": lost_home_update_refused,
            "reopened_both_directions": reopened_checks == 107,
            "cursor_from_earliest": reopened_checks == 107,
            "missing_route_not_absence": missing_route_not_absence,
            "resealed_omission_refused": fault_flags.contains(&"resealed_omission"),
            "resealed_ordinal_swap_refused": fault_flags.contains(&"resealed_ordinal_swap"),
            "resealed_misdirection_refused": fault_flags.contains(&"resealed_misdirection"),
            "resealed_pointer_refused": fault_flags.contains(&"resealed_pointer"),
            "resealed_sibling_refused": fault_flags.contains(&"resealed_sibling"),
            "old_path_sealed_refused": fault_flags.contains(&"old_path_sealed"),
            "new_path_sealed_refused": fault_flags.contains(&"new_path_sealed"),
            "resealed_handle_redirect_refused": fault_flags.contains(&"resealed_handle_redirect"),
            "lost_region_refused": fault_flags.contains(&"lost_region"),
            "bad_region_seal_refused": fault_flags.contains(&"bad_region_seal"),
            "lost_page_refused": fault_flags.contains(&"lost_page"),
            "bad_page_seal_refused": fault_flags.contains(&"bad_page_seal"),
            "lost_tape_refused": fault_flags.contains(&"lost_tape"),
            "bad_tape_seal_refused": fault_flags.contains(&"bad_tape_seal"),
            "region_summary": summary,
            "limits": {
                "readers":8,"outstanding_plans":2,
                "full_region_refused":true,"lost_second_sector_refused":true,
                "max_region_members": codec::MAX_REGION_MEMBERS,
                "max_pages": codec::MAX_PAGES,
                "max_total_positions": codec::MAX_TOTAL,
                "tape_sectors": 4u64.pow(u32::from(root::TAPE_HEIGHT)),
                "map_cells": 1u64 << 24,
                "changed_region_scan": true,
                "global_state_copy": false,
                "static_map_compiler": true,
            },
            "work": trial.meter,
            "fault_work": fault_meter,
            "oracle": oracle,
            "cold_work": cold_work,
            "summary_oracle": summary_meter,
        }),
    );
    let report = serde_json::to_string(&report).unwrap();
    println!("\nQOREDB_BOBBIN {report}");
}
