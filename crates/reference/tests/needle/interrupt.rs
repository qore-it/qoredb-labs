//! Interruption recovery on both sides of the local selection switch.
use super::codec::Capsule;
use super::format::FileKind;
use super::gate::{Meter, Recovery, Staged, Writer};
use super::lookup::lookup_name;
use super::route::{Interrupt, build_batch, publish_proposal, submit};
use super::store::Store;
use super::support::{capsule, check_all, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;

pub fn interrupts(
    store: &Store,
    current: &mut Writer,
    rows_input: &[Capsule],
    mut tag: u64,
    m: &mut Meter,
    oracle: &mut Meter,
) -> (Vec<Capsule>, Value) {
    let dir = &store.dir;
    let gate = &store.gate;
    let high = super::format::capsule_arena(&rows_input[0]).unwrap();
    let scope = high[0];
    let mut rows = rows_input.to_vec();
    let seal_path = dir.join("tape.seal");
    let before_switch = capsule(scope, name_for(scope, 0x4444, &suffix_value(60001)), tag);
    let p_before = build_batch(store, gate, std::slice::from_ref(&before_switch), m).unwrap();
    let saved_route_pin = gate.route_pin(high).unwrap();
    assert_eq!(
        publish_proposal(
            store,
            gate,
            current,
            &p_before,
            std::slice::from_ref(&before_switch),
            Interrupt::BeforeSwitch,
            m,
        )
        .unwrap_err(),
        "interrupted-before-switch"
    );
    assert!(gate.dirty() && gate.staged().is_some() && !gate.staged().unwrap().committed);
    for f in &p_before.new_files {
        assert!(store.path(&f.pin).exists());
    }
    assert_eq!(store.open_reader(gate, m).unwrap_err(), "dirty");
    let before = m.clone();
    let (store_r, recovery) = Store::open(dir, gate, m).unwrap();
    assert_eq!(recovery, Recovery::RolledBack);
    let rollback_delta = m.diff(&before);
    assert_eq!(
        rollback_delta.abandoned_files,
        p_before.new_files.len() as u64
    );
    assert!(rollback_delta.abandoned_bytes > 0 && rollback_delta.tape_truncated_bytes > 0);
    assert_eq!(gate.route_pin(high), Some(saved_route_pin));
    assert!(!gate.dirty() && gate.staged().is_none());
    for f in &p_before.new_files {
        assert!(!store_r.path(&f.pin).exists());
    }
    let mut writer = store_r.open_writer(gate, m).unwrap();
    let expected_ordinal = rows.len() as u64 + 1;
    let res = submit(
        &store_r,
        gate,
        &mut writer,
        &before_switch,
        Interrupt::None,
        m,
    )
    .unwrap();
    assert_eq!(res.ordinal, expected_ordinal);
    rows.push(before_switch);
    tag += 1;

    let after_switch = capsule(scope, name_for(scope, 0x4444, &suffix_value(60002)), tag);
    let p_after = build_batch(&store_r, gate, std::slice::from_ref(&after_switch), m).unwrap();
    let old_reader = store_r.open_reader(gate, m).unwrap();
    let old_route_pin = gate.route_pin(high).unwrap();
    assert_eq!(
        publish_proposal(
            &store_r,
            gate,
            &mut writer,
            &p_after,
            std::slice::from_ref(&after_switch),
            Interrupt::AfterSwitch,
            m,
        )
        .unwrap_err(),
        "interrupted-after-switch"
    );
    assert!(gate.dirty() && gate.staged().unwrap().committed);
    let staged: Staged = gate.staged().unwrap();
    let saved_seals = fs::read(&seal_path).unwrap();
    fs::write(&seal_path, &saved_seals[..saved_seals.len() - 32]).unwrap();
    assert_eq!(Store::open(dir, gate, m).err(), Some("tape cut"));
    assert!(gate.dirty());
    fs::write(&seal_path, &saved_seals).unwrap();
    let mut bad_seal = saved_seals.clone();
    *bad_seal.last_mut().unwrap() ^= 1;
    fs::write(&seal_path, &bad_seal).unwrap();
    assert_eq!(Store::open(dir, gate, m).err(), Some("tape-seal"));
    assert!(gate.dirty());
    fs::write(&seal_path, &saved_seals).unwrap();
    let page_file = p_after
        .new_files
        .iter()
        .find(|f| f.kind == FileKind::Page)
        .unwrap();
    let page_path = store_r.path(&page_file.pin);
    let saved_new_page = fs::read(&page_path).unwrap();
    fs::remove_file(&page_path).unwrap();
    assert!(Store::open(dir, gate, m).is_err());
    assert!(gate.dirty());
    fs::write(&page_path, &saved_new_page).unwrap();
    let rule = super::tamper::candidate_rules(&p_after)
        .rules
        .pop()
        .unwrap();
    let route = super::format::RouteFile::decode(
        &p_after
            .new_files
            .iter()
            .find(|f| f.kind == FileKind::Route)
            .unwrap()
            .raw,
    )
    .unwrap();
    let source = route.page_ref(rule.source).unwrap().0.pin(high);
    assert!(!staged.new_files.contains(&source));
    let path = store_r.path(&source);
    let mut bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(Store::open(dir, gate, m).err(), Some("miss-recovery"));
    assert!(gate.dirty());
    bytes[33] ^= 1;
    fs::write(&path, &bytes).unwrap();
    assert_eq!(Store::open(dir, gate, m).err(), Some("recovery-digest"));
    assert!(gate.dirty());
    bytes[33] ^= 1;
    fs::write(&path, bytes).unwrap();
    let before = m.clone();
    let (store_c, recovery) = Store::open(dir, gate, m).unwrap();
    assert_eq!(recovery, Recovery::ValidatedAfter);
    let commit_delta = m.diff(&before);
    assert!(commit_delta.recovery_read_bytes > 0);
    assert_eq!(commit_delta.retired_files, p_after.old_files.len() as u64);
    assert!(!gate.dirty() && gate.staged().is_none());
    assert!(!store_c.path(&old_route_pin).exists());
    assert_eq!(
        lookup_name(&store_c, gate, &old_reader, scope, &after_switch.name, m).unwrap_err(),
        "stale-selector"
    );
    let fresh = store_c.open_reader(gate, m).unwrap();
    let hit = lookup_name(&store_c, gate, &fresh, scope, &after_switch.name, m)
        .unwrap()
        .unwrap();
    assert!(same(&hit, &after_switch));
    rows.push(after_switch);
    check_all(&store_c, gate, &rows, oracle).unwrap();
    let mut unique = BTreeSet::new();
    for row in &rows {
        assert!(unique.insert(row.name));
    }
    (
        vec![before_switch, after_switch],
        json!({
            "before_switch": {
                "recovery": "RolledBack",
                "delta": rollback_delta,
                "new_files": p_before.new_files.len(),
                "old_route_preserved": true,
                "new_files_removed": true,
                "then_committed": true,
            },
            "after_switch": {
                "recovery": "ValidatedAfter",
                "delta": commit_delta,
                "missing_seal_refused": true,
                "bad_seal_refused": true,
                "missing_new_page_refused": true,
                "missing_and_damaged_source_refused":true,
                "staged": { "old_files": staged.old_files.len(), "new_files": staged.new_files.len() },
                "old_reader_stale": true,
                "old_files_retired": true,
                "old_route_removed": true,
            },
            "rows_verified": rows.len(),
        }),
    )
}
