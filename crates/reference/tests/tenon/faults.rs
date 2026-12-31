//! Permissions, stale/missing evidence, re-sealed proposals and interruptions.
use super::format::{Prefix, SLOT_BYTES};
use super::gate::Meter;
use super::lookup::{lookup_name, lookup_ordinal};
use super::reseal::{base_residual, reject, update_residual};
use super::route::{Interrupt, build_batch, publish_proposal, submit};
use super::store::Store;
use super::support::{capsule, check_all, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub fn run(root: &Path) -> (Meter, Value) {
    let dir = root.join("changes");
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let a = Prefix {
        scope: 1,
        high: 0x5555_5555,
    };
    let mut rows = Vec::new();
    let mut tag = 1u64;
    for v in [10u64, 20, 30, 40] {
        let row = capsule(1, name_for(a.high, suffix_value(v)), tag);
        assert_eq!(
            submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m)
                .unwrap()
                .ordinal,
            tag
        );
        rows.push(row);
        tag += 1;
    }
    let old_reader = store.open_reader(&gate, &mut m).unwrap();
    let fresh50 = capsule(1, name_for(a.high, suffix_value(50)), tag);
    let prepared = build_batch(&store, &gate, std::slice::from_ref(&fresh50), &mut m).unwrap();
    gate.revoke().unwrap();
    assert_eq!(store.open_reader(&gate, &mut m).unwrap_err(), "denied");
    assert_eq!(
        lookup_name(
            &store,
            &gate,
            &old_reader,
            rows[0].scope,
            &rows[0].name,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    assert_eq!(
        submit(
            &store,
            &gate,
            &mut writer,
            &rows[0],
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    assert_eq!(store.open_writer(&gate, &mut m).unwrap_err(), "denied");
    gate.regrant().unwrap();
    assert_eq!(
        lookup_name(
            &store,
            &gate,
            &old_reader,
            rows[0].scope,
            &rows[0].name,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    let fresh_reader = store.open_reader(&gate, &mut m).unwrap();
    assert!(
        lookup_name(
            &store,
            &gate,
            &fresh_reader,
            rows[0].scope,
            &rows[0].name,
            &mut m
        )
        .unwrap()
        .is_some()
    );
    assert_eq!(
        submit(
            &store,
            &gate,
            &mut writer,
            &rows[0],
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    assert_eq!(
        reject(&store, &gate, &mut writer, &prepared, &fresh50, &mut m),
        "old-proposal"
    );
    submit(
        &store,
        &gate,
        &mut writer,
        &fresh50,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    rows.push(fresh50);
    tag += 1;

    let b = Prefix {
        scope: 2,
        high: 0x6666_6666,
    };
    let singleton = capsule(2, name_for(b.high, suffix_value(100)), tag);
    submit(
        &store,
        &gate,
        &mut writer,
        &singleton,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    rows.push(singleton);
    tag += 1;

    let reader = store.open_reader(&gate, &mut m).unwrap();
    let leaf = gate.route(a).unwrap().into_iter().next().unwrap();
    let pivot_path = store.path(&leaf.pivot_pin);
    let residual_path = store.path(leaf.residual_pin.as_ref().unwrap());
    let saved_pivot = fs::read(&pivot_path).unwrap();
    let saved_residual = fs::read(&residual_path).unwrap();
    fs::rename(&pivot_path, pivot_path.with_extension("off")).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "miss-pivot"
    );
    assert!(lookup_ordinal(&store, &gate, &reader, 1, &mut m).is_ok());
    fs::rename(pivot_path.with_extension("off"), &pivot_path).unwrap();
    fs::rename(&residual_path, residual_path.with_extension("off")).unwrap();
    let before = m.clone();
    assert!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m)
            .unwrap()
            .is_some()
    );
    let equality_delta = m.diff(&before);
    assert_eq!(equality_delta.lookup_residual_reads, 0);
    assert!(equality_delta.lookup_pivot_reads > 0 && equality_delta.tape_reads > 0);
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[1].scope, &rows[1].name, &mut m).unwrap_err(),
        "miss-residual"
    );
    let absent_name = name_for(a.high, suffix_value(60));
    assert!(lookup_name(&store, &gate, &reader, 1, &absent_name, &mut m).is_err());
    fs::rename(residual_path.with_extension("off"), &residual_path).unwrap();
    assert!(
        lookup_name(&store, &gate, &reader, 1, &absent_name, &mut m)
            .unwrap()
            .is_none()
    );
    let empty_leaf = gate.route(b).unwrap().into_iter().next().unwrap();
    assert!(empty_leaf.residual_pin.is_none());
    let before = m.clone();
    let empty_absent = name_for(b.high, suffix_value(200));
    assert!(
        lookup_name(&store, &gate, &reader, 2, &empty_absent, &mut m)
            .unwrap()
            .is_none()
    );
    let empty_delta = m.diff(&before);
    assert_eq!(empty_delta.lookup_residual_reads, 0);
    assert_eq!(empty_delta.tape_reads, 0);
    assert!(empty_delta.lookup_pivot_reads > 0);

    fs::rename(&pivot_path, pivot_path.with_extension("off")).unwrap();
    fs::rename(&residual_path, residual_path.with_extension("off")).unwrap();
    assert!(lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).is_err());
    let tape_only = rows.len();
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut m).unwrap();
        assert!(same(&got, row));
    }
    fs::rename(pivot_path.with_extension("off"), &pivot_path).unwrap();
    fs::rename(residual_path.with_extension("off"), &residual_path).unwrap();
    let mut bad = saved_pivot.clone();
    bad[0] ^= 1;
    fs::write(&pivot_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "pivot-proof"
    );
    fs::write(&pivot_path, &saved_pivot).unwrap();
    let mut bad = saved_residual.clone();
    bad[32] ^= 1;
    fs::write(&residual_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[1].scope, &rows[1].name, &mut m).unwrap_err(),
        "residual-proof"
    );
    fs::write(&residual_path, &saved_residual).unwrap();
    let tape_path = dir.join("tape.bin");
    let saved_tape = fs::read(&tape_path).unwrap();
    let mut bad = saved_tape.clone();
    bad[0] ^= 1;
    fs::write(&tape_path, &bad).unwrap();
    assert_eq!(
        lookup_ordinal(&store, &gate, &reader, 1, &mut m).unwrap_err(),
        "tape-seal"
    );
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "tape-seal"
    );
    fs::write(&tape_path, &saved_tape).unwrap();

    let fresh60 = capsule(1, name_for(a.high, suffix_value(60)), tag);
    let base = build_batch(&store, &gate, std::slice::from_ref(&fresh60), &mut m).unwrap();
    let base_raw = base_residual(&base);
    let mut duplicate = base.clone();
    let mut raw = base_raw.clone();
    let first = raw[32..32 + SLOT_BYTES].to_vec();
    raw[32 + SLOT_BYTES..32 + 2 * SLOT_BYTES].copy_from_slice(&first);
    update_residual(&mut duplicate, raw);
    let duplicate_err = reject(&store, &gate, &mut writer, &duplicate, &fresh60, &mut m);
    assert_eq!(duplicate_err, "duplicate-member");
    let mut omitted = base.clone();
    let mut raw = base_raw[..32 + 4 * SLOT_BYTES].to_vec();
    raw[15] = 4;
    update_residual(&mut omitted, raw);
    let omitted_err = reject(&store, &gate, &mut writer, &omitted, &fresh60, &mut m);
    let mut wrong_position = base.clone();
    let mut raw = base_raw.clone();
    let at = 32 + 4 * SLOT_BYTES + 12;
    let ord = u64::from_le_bytes(raw[at..at + 8].try_into().unwrap());
    raw[at..at + 8].copy_from_slice(&(ord + 1).to_le_bytes());
    update_residual(&mut wrong_position, raw);
    super::delta::reject_position(&store, &gate, &wrong_position, &mut m);
    let position_err = reject(
        &store,
        &gate,
        &mut writer,
        &wrong_position,
        &fresh60,
        &mut m,
    );
    let mut misplaced = base.clone();
    let mut raw = base_raw.clone();
    let at = 32 + 4 * SLOT_BYTES;
    raw[at..at + 12].copy_from_slice(&suffix_value(5));
    update_residual(&mut misplaced, raw);
    let misplaced_err = reject(&store, &gate, &mut writer, &misplaced, &fresh60, &mut m);
    assert_eq!(misplaced_err, "misplaced-boundary");
    let mut noncanonical = base.clone();
    let mut raw = base_raw.clone();
    raw.extend_from_slice(&[0u8; SLOT_BYTES]);
    update_residual(&mut noncanonical, raw);
    let canonical_err = reject(&store, &gate, &mut writer, &noncanonical, &fresh60, &mut m);
    assert_eq!(canonical_err, "residual-length");
    let mut wrong_input = fresh60;
    wrong_input.intent[0] ^= 1;
    assert!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &base,
            std::slice::from_ref(&wrong_input),
            Interrupt::None,
            &mut m
        )
        .is_err()
    );
    submit(
        &store,
        &gate,
        &mut writer,
        &fresh60,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    rows.push(fresh60);
    tag += 1;

    let before_switch = capsule(1, name_for(a.high, suffix_value(70)), tag);
    let p_before =
        build_batch(&store, &gate, std::slice::from_ref(&before_switch), &mut m).unwrap();
    let old_route = gate.route(a).unwrap();
    let old_tape = store.tape_lengths().unwrap();
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &p_before,
            std::slice::from_ref(&before_switch),
            Interrupt::BeforeSwitch,
            &mut m
        )
        .unwrap_err(),
        "interrupted-before-switch"
    );
    assert!(gate.dirty() && gate.staged().is_some() && !gate.staged().unwrap().committed);
    for file in &p_before.new_files {
        assert!(store.path(&file.file.pin).exists());
    }
    assert_eq!(store.open_reader(&gate, &mut m).unwrap_err(), "dirty");
    let before = m.clone();
    let (store_r, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, super::gate::Recovery::RolledBack);
    let rollback_delta = m.diff(&before);
    assert_eq!(
        rollback_delta.abandoned_files,
        p_before.new_files.len() as u64
    );
    assert!(rollback_delta.abandoned_bytes > 0 && rollback_delta.tape_truncated_bytes > 0);
    assert_eq!(store_r.tape_lengths().unwrap(), old_tape);
    assert_eq!(gate.route(a).unwrap(), old_route);
    assert!(!gate.dirty() && gate.staged().is_none());
    for file in &p_before.new_files {
        assert!(!store_r.path(&file.file.pin).exists());
    }
    let res = submit(
        &store_r,
        &gate,
        &mut writer,
        &before_switch,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(res.ordinal, tag);
    rows.push(before_switch);
    tag += 1;

    let after_switch = capsule(1, name_for(a.high, suffix_value(80)), tag);
    let p_after =
        build_batch(&store_r, &gate, std::slice::from_ref(&after_switch), &mut m).unwrap();
    let old_reader2 = store_r.open_reader(&gate, &mut m).unwrap();
    let old_route2 = gate.route(a).unwrap();
    let retired = old_route2
        .iter()
        .flat_map(|p| std::iter::once(&p.pivot_pin).chain(p.residual_pin.as_ref()))
        .filter(|&old| {
            p_after
                .new_route
                .iter()
                .all(|p| &p.pivot_pin != old && p.residual_pin.as_ref() != Some(old))
        })
        .count();
    assert_eq!(
        publish_proposal(
            &store_r,
            &gate,
            &mut writer,
            &p_after,
            std::slice::from_ref(&after_switch),
            Interrupt::AfterSwitch,
            &mut m
        )
        .unwrap_err(),
        "interrupted-after-switch"
    );
    assert!(gate.dirty() && gate.staged().unwrap().committed);
    let staged = gate.retained();
    let seal_path = dir.join("tape.seal");
    let saved_seals = fs::read(&seal_path).unwrap();
    fs::write(&seal_path, &saved_seals[..saved_seals.len() - 32]).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).err(), Some("tape cut"));
    assert!(gate.dirty() && store_r.path(&old_route2[0].pivot_pin).exists());
    fs::write(&seal_path, &saved_seals).unwrap();
    let mut bad_seal = saved_seals.clone();
    *bad_seal.last_mut().unwrap() ^= 1;
    fs::write(&seal_path, &bad_seal).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).err(), Some("tape-seal"));
    assert!(gate.dirty());
    fs::write(&seal_path, &saved_seals).unwrap();
    let staged_file = p_after.new_files.last().unwrap();
    let file_path = store_r.path(&staged_file.file.pin);
    let saved_file = fs::read(&file_path).unwrap();
    fs::remove_file(&file_path).unwrap();
    assert!(Store::open(&dir, &gate, &mut m).is_err());
    assert!(gate.dirty());
    fs::write(&file_path, &saved_file).unwrap();
    super::delta::challenge(&store_r, &gate, &old_route2[0], &mut m);
    let before = m.clone();
    let (store_c, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, super::gate::Recovery::ValidatedAfter);
    let commit_delta = m.diff(&before);
    assert!(commit_delta.recovery_read_bytes > 0);
    assert_eq!(commit_delta.retired_files, retired as u64);
    assert!(!gate.dirty() && gate.staged().is_none());
    assert_eq!(
        lookup_name(
            &store_c,
            &gate,
            &old_reader2,
            after_switch.scope,
            &after_switch.name,
            &mut m
        )
        .unwrap_err(),
        "stale-selector"
    );
    let fresh = store_c.open_reader(&gate, &mut m).unwrap();
    let hit = lookup_name(
        &store_c,
        &gate,
        &fresh,
        after_switch.scope,
        &after_switch.name,
        &mut m,
    )
    .unwrap()
    .unwrap();
    assert!(same(&hit, &after_switch));
    rows.push(after_switch);
    check_all(&store_c, &gate, &rows, &mut oracle).unwrap();

    let (am, admission_value) = super::admission::run(root);
    m.merge(&am);
    (
        m.clone(),
        json!({
            "permissions": {
                "old_proposal_refused": "old-proposal",
                "revoked_denied": true,
                "old_reader_refused": "old-owner",
                "regranted_fresh_reader": true,
                "old_writer_refused": "old-owner",
                "fresh_writer_submit": true,
            },
            "missing_damage": {
                "missing_pivot": "miss-pivot",
                "tape_only_replay": tape_only,
                "equality_without_residual_body": true,
                "equality_delta": equality_delta,
                "offline_residual_hit": "miss-residual",
                "offline_residual_interior_miss": "miss-residual",
                "empty_residual_interior_miss": true,
                "empty_delta": empty_delta,
                "damaged_pivot": "pivot-proof",
                "damaged_residual": "residual-proof",
                "damaged_tape": "tape-seal",
            },
            "resealed": {
                "duplicate": duplicate_err,
                "omitted": omitted_err,
                "wrong_position": position_err,
                "misplaced_boundary": misplaced_err,
                "noncanonical_length": canonical_err,
                "wrong_input": true,
                "writes_before_selection": 0,
            },
            "before_switch": {
                "recovery": "RolledBack",
                "delta": rollback_delta,
                "old_route_preserved": true,
                "new_files_removed": true,
                "then_committed": true,
            },
            "after_switch": {
                "staged": staged,
                "missing_seal_refused": true,
                "bad_seal_refused": true,
                "missing_selected_or_retained_pivot_refused": true,
                "recovery": "ValidatedAfter",
                "delta": commit_delta,
                "old_reader_stale": true,
                "old_files_retired": true,
            },
            "admission": admission_value,
            "rows_verified": rows.len(),
            "work": m,
            "oracle": oracle,
        }),
    )
}
