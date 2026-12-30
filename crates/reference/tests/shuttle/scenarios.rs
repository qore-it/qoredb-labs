//! Permission, admission, recovery and selected-file corruption checks.
use super::checks::{capsule, config, content_eq, delta, insert_all, seq_name};
use super::files::{
    Meter, Recovery, Store, journal_path, leaf_path, read_at, selector_get, selector_path,
    tape_lengths, tape_path, tape_seal_path, write_at_sync,
};
use super::format::{LEAF_NAMES, LEAF_OSEALS};
use super::lookup::{lookup, lookup_ordinal};
use super::update::{Interrupt, publish_plan, stage_plan, submit};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

pub(super) fn permissions(root: &Path) -> (Meter, Value) {
    let dir = root.join("permissions");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let mut gate = store.gate.clone();
    let (mut writer, old_reader) = config(&store, &gate, &mut m);
    let a = capsule(seq_name(1, 10), 10);
    let b = capsule(seq_name(1, 20), 20);
    submit(&store, &gate, &mut writer, &a, Interrupt::None, &mut m).unwrap();
    let before = m.clone();
    submit(&store, &gate, &mut writer, &b, Interrupt::None, &mut m).unwrap();
    assert_eq!(
        lookup(&store, &gate, &old_reader, &a.name, &mut m).unwrap_err(),
        "stale-selector"
    );
    let fresh = store.open_reader(&gate, &mut m).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &fresh, &b.name, &mut m)
            .unwrap()
            .unwrap(),
        &b
    ));
    let copied = gate.clone();
    let c = capsule(seq_name(1, 30), 30);
    let staged = stage_plan(&store, &gate, &writer, &c, &mut m).unwrap();
    gate.revoke().unwrap();
    assert_eq!(store.open_reader(&copied, &mut m), Err("denied"));
    assert_eq!(store.open_reader(&gate, &mut m).unwrap_err(), "denied");
    assert_eq!(
        lookup(&store, &gate, &fresh, &a.name, &mut m).unwrap_err(),
        "old-owner"
    );
    assert_eq!(
        submit(
            &store,
            &gate,
            &mut writer,
            &capsule(seq_name(1, 30), 30),
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    assert_eq!(store.open_writer(&gate, &mut m).unwrap_err(), "denied");
    gate.regrant().unwrap();
    assert_eq!(
        lookup(&store, &gate, &fresh, &a.name, &mut m).unwrap_err(),
        "old-owner"
    );
    let reader = store.open_reader(&gate, &mut m).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &reader, &a.name, &mut m)
            .unwrap()
            .unwrap(),
        &a
    ));
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    assert_eq!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &staged,
            &c,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    for _ in 0..3 {
        submit(&store, &gate, &mut writer, &c, Interrupt::None, &mut m).unwrap();
    }
    let writer_epochs = delta(&m, &before).directory_reads;
    (
        m,
        json!({
            "stale_refused": true,
            "revoked_denied": true,
            "regranted": true,
            "writer_epochs": writer_epochs,
        }),
    )
}

pub(super) fn admission(root: &Path) -> (Meter, Value) {
    let dir = root.join("admission");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    super::update::prospective_reserve(&store, &gate, &mut writer, 8, &mut m).unwrap();
    let (sel, digest) = store.selector(&mut m).unwrap();
    assert_eq!(sel.reserved, 8);
    let before = m.clone();
    assert_eq!(
        super::update::prospective_reserve(&store, &gate, &mut writer, 1, &mut m).unwrap_err(),
        "ninth"
    );
    let d = delta(&m, &before);
    assert_eq!(d.directory_write_bytes, 0);
    assert_eq!(store.selector(&mut m).unwrap().1, digest);
    super::update::prospective_release(&store, &gate, &mut writer, 2, &mut m).unwrap();
    assert_eq!(store.selector(&mut m).unwrap().0.reserved, 6);
    super::update::prospective_reserve(&store, &gate, &mut writer, 2, &mut m).unwrap();
    assert_eq!(store.selector(&mut m).unwrap().0.reserved, 8);
    let _ = writer;
    drop(store);
    let (store, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, Recovery::Clean);
    let (sel, _) = store.selector(&mut m).unwrap();
    assert_eq!(sel.reserved, 8);
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let c = capsule(seq_name(1, 10), 10);
    assert_eq!(
        submit(&store, &gate, &mut writer, &c, Interrupt::None, &mut m).unwrap_err(),
        "ninth"
    );
    assert_eq!(store.selector(&mut m).unwrap().0.through, 0);
    super::update::prospective_release(&store, &gate, &mut writer, 1, &mut m).unwrap();
    let result = submit(&store, &gate, &mut writer, &c, Interrupt::None, &mut m).unwrap();
    assert_eq!((result.ordinal, result.replay), (1, false));
    assert_eq!(store.selector(&mut m).unwrap().0.reserved, 7);
    super::update::prospective_release(&store, &gate, &mut writer, 7, &mut m).unwrap();
    (
        m,
        json!({
            "front_limit": 8,
            "ninth_refused": true,
            "reserved_persisted": true,
            "released_reused": true,
        }),
    )
}

pub(super) fn recovery(root: &Path) -> (Meter, Value) {
    let dir = root.join("recovery");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let (mut writer, _) = config(&store, &gate, &mut m);
    let rows: Vec<_> = [10u128, 20, 30, 40, 50, 60, 70, 80]
        .into_iter()
        .map(|v| capsule(seq_name(1, v), v as u64))
        .collect();
    insert_all(&store, &gate, &mut writer, &rows, &mut m);
    let (old_sel, old_digest) = store.selector(&mut m).unwrap();
    assert_eq!(old_sel.through, 8);
    let b = capsule(seq_name(1, 15), 15);
    let plan = stage_plan(&store, &gate, &writer, &b, &mut m).unwrap();
    assert!(plan.new_leaf.is_some() && !plan.changes.is_empty());
    let pre_reader = store.open_reader(&gate, &mut m).unwrap();
    assert_eq!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &plan,
            &b,
            Interrupt::BeforeSelector,
            &mut m
        )
        .unwrap_err(),
        "interrupted-before-selector"
    );
    assert!(journal_path(&dir).exists());
    let path = journal_path(&dir);
    let original = fs::read(&path).unwrap();
    let mut changed = original.clone();
    let end = changed.len() - 32;
    changed[end - 1] ^= 1;
    let seal = super::format::sha256(&changed[..end]);
    changed[end..].copy_from_slice(&seal);
    fs::write(&path, changed).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).unwrap_err(), "journal pin");
    fs::remove_file(&path).unwrap();
    assert_eq!(
        Store::open(&dir, &gate, &mut m).unwrap_err(),
        "miss-journal"
    );
    assert_eq!(store.ensure_clean(), Err("dirty"));
    fs::write(path, original).unwrap();
    assert_eq!(store.ensure_clean().unwrap_err(), "dirty");
    assert_eq!(
        lookup(&store, &gate, &pre_reader, &rows[0].name, &mut m).unwrap_err(),
        "dirty"
    );
    let (dirty_sel, dirty_digest) = selector_get(&dir, &mut m).unwrap();
    assert_eq!((dirty_digest, dirty_sel.through), (old_digest, 8));
    let first = &plan.changes[0];
    let garbage = vec![0xaau8; first.value_len()];
    write_at_sync(&leaf_path(&dir, first.leaf), first.value_offset(), &garbage).unwrap();
    if let Some((id, _, _)) = &plan.new_leaf {
        let path = leaf_path(&dir, *id);
        let mut bad = fs::read(&path).unwrap();
        bad[LEAF_NAMES] ^= 0x55;
        fs::write(&path, bad).unwrap();
    }
    let before = m.clone();
    let (store, result) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(result, Recovery::RolledBack);
    assert_eq!(delta(&m, &before).recovery_rollbacks, 1);
    assert!(!journal_path(&dir).exists());
    assert!(
        plan.new_leaf
            .as_ref()
            .is_some_and(|(id, _, _)| !leaf_path(&dir, *id).exists())
    );
    assert_eq!(tape_lengths(&dir).unwrap(), (8, 8));
    let reader = store.open_reader(&gate, &mut m).unwrap();
    for row in &rows {
        assert!(content_eq(
            &lookup(&store, &gate, &reader, &row.name, &mut m)
                .unwrap()
                .unwrap(),
            row
        ));
    }
    assert!(
        lookup(&store, &gate, &reader, &b.name, &mut m)
            .unwrap()
            .is_none()
    );
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let retry = submit(&store, &gate, &mut writer, &b, Interrupt::None, &mut m).unwrap();
    assert_eq!(retry.ordinal, 9);
    let (after_b, _) = store.selector(&mut m).unwrap();
    if let Some((id, _, _)) = &plan.new_leaf {
        assert!(after_b.leaves.iter().any(|d| d.id == *id));
    }
    let c = capsule(seq_name(1, 90), 90);
    let plan2 = stage_plan(&store, &gate, &writer, &c, &mut m).unwrap();
    let after_digest = plan2.after.digest().unwrap();
    let reader_before_post = store.open_reader(&gate, &mut m).unwrap();
    assert_eq!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &plan2,
            &c,
            Interrupt::AfterSelector,
            &mut m
        )
        .unwrap_err(),
        "interrupted-after-selector"
    );
    assert!(journal_path(&dir).exists());
    assert_eq!(selector_get(&dir, &mut m).unwrap().1, after_digest);
    assert_eq!(
        lookup(&store, &gate, &reader_before_post, &c.name, &mut m).unwrap_err(),
        "dirty"
    );
    let (store, result) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(result, Recovery::ValidatedAfter);
    assert!(!journal_path(&dir).exists());
    let reader = store.open_reader(&gate, &mut m).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &reader, &c.name, &mut m)
            .unwrap()
            .unwrap(),
        &c
    ));
    assert!(content_eq(
        &lookup_ordinal(&store, &gate, &reader, 10, &mut m).unwrap(),
        &c
    ));
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let before = m.clone();
    let replay = submit(&store, &gate, &mut writer, &c, Interrupt::None, &mut m).unwrap();
    assert!(replay.replay && replay.ordinal == 10);
    let d = delta(&m, &before);
    assert_eq!(
        (
            d.data_write_bytes,
            d.tape_write_bytes,
            d.directory_write_bytes
        ),
        (0, 0, 0)
    );
    let d_cap = capsule(seq_name(1, 95), 95);
    let plan3 = stage_plan(&store, &gate, &writer, &d_cap, &mut m).unwrap();
    assert!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &plan3,
            &d_cap,
            Interrupt::AfterSelector,
            &mut m
        )
        .is_err()
    );
    let cut = &plan3.changes[0];
    write_at_sync(
        &leaf_path(&dir, cut.leaf),
        cut.value_offset(),
        &[0x11u8; 16][..cut.value_len()],
    )
    .unwrap();
    let result = Store::open(&dir, &gate, &mut m);
    assert!(matches!(result, Err(e) if e == "after-selector-invalid"));
    assert!(journal_path(&dir).exists());
    (
        m,
        json!({
            "pre_selector_rollback": true,
            "lost_or_resealed_journal_refused":true,
            "partial_overwrite_restored": true,
            "new_leaf_removed": true,
            "dirty_service_refused": true,
            "post_selector_validated": true,
            "lost_reply_replay": true,
            "after_selector_corruption_refused": true,
        }),
    )
}

pub(super) fn corruption(root: &Path) -> (Meter, Value) {
    let dir = root.join("corruption");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let (mut writer, _) = config(&store, &gate, &mut m);
    let a = capsule(seq_name(1, 10), 10);
    let b = capsule(seq_name(1, 20), 20);
    submit(&store, &gate, &mut writer, &a, Interrupt::None, &mut m).unwrap();
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let (sel, _) = store.selector(&mut m).unwrap();
    let leaf = leaf_path(&dir, sel.leaves[0].id);
    let saved_leaf = fs::read(&leaf).unwrap();
    let saved_tape = fs::read(tape_path(&dir)).unwrap();
    let saved_seal = fs::read(tape_seal_path(&dir)).unwrap();
    let saved_selector = fs::read(selector_path(&dir)).unwrap();
    let mut bad = saved_leaf.clone();
    bad[LEAF_NAMES] ^= 0x40;
    fs::write(&leaf, &bad).unwrap();
    assert!(lookup(&store, &gate, &reader, &a.name, &mut m).is_err());
    assert!(lookup(&store, &gate, &reader, &b.name, &mut m).is_err());
    fs::write(&leaf, &saved_leaf).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &reader, &a.name, &mut m)
            .unwrap()
            .unwrap(),
        &a
    ));
    assert!(
        lookup(&store, &gate, &reader, &b.name, &mut m)
            .unwrap()
            .is_none()
    );
    let mut bad = saved_leaf.clone();
    bad[LEAF_OSEALS] ^= 1;
    fs::write(&leaf, &bad).unwrap();
    assert!(lookup(&store, &gate, &reader, &a.name, &mut m).is_err());
    fs::write(&leaf, &saved_leaf).unwrap();
    let backup = leaf_path(&dir, 999);
    fs::rename(&leaf, &backup).unwrap();
    assert!(lookup(&store, &gate, &reader, &a.name, &mut m).is_err());
    assert!(lookup(&store, &gate, &reader, &b.name, &mut m).is_err());
    fs::rename(&backup, &leaf).unwrap();
    let mut bad = saved_tape.clone();
    bad[0] ^= 1;
    fs::write(tape_path(&dir), &bad).unwrap();
    assert!(lookup(&store, &gate, &reader, &a.name, &mut m).is_err());
    fs::write(tape_path(&dir), &saved_tape).unwrap();
    let mut bad = saved_seal.clone();
    bad[0] ^= 1;
    fs::write(tape_seal_path(&dir), &bad).unwrap();
    assert!(lookup(&store, &gate, &reader, &a.name, &mut m).is_err());
    fs::write(tape_seal_path(&dir), &saved_seal).unwrap();
    let mut bad = saved_selector.clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    fs::write(selector_path(&dir), &bad).unwrap();
    assert!(lookup(&store, &gate, &reader, &a.name, &mut m).is_err());
    assert!(store.selector(&mut m).is_err());
    fs::write(selector_path(&dir), &saved_selector).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &reader, &a.name, &mut m)
            .unwrap()
            .unwrap(),
        &a
    ));
    let mut check = [0u8; 16];
    read_at(&selector_path(&dir), 0, &mut check).unwrap();
    (
        m,
        json!({
            "name_cell_damage": true,
            "ord_seal_damage": true,
            "missing_selected_leaf": true,
            "missing_negative": true,
            "tape_record_damage": true,
            "tape_seal_damage": true,
            "selector_damage": true,
            "restored_lookup": true,
        }),
    )
}
