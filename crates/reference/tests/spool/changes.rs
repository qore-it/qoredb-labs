//! Permissions, damage, re-sealed proposals, interrupted insert and admission.
use super::codec::Capsule;
use super::format::Prefix;
use super::gate::{Gate, Meter, Recovery, Writer};
use super::lookup::{lookup_name, lookup_ordinal};
use super::route::{Interrupt, Kind, Proposal, build_proposal, publish_proposal, submit};
use super::store::{Store, release, reserve};
use super::support::{capsule, check_all, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

fn reject(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    proposal: &Proposal,
    capsule: &Capsule,
    expected: &'static str,
    m: &mut Meter,
) {
    let before = m.clone();
    assert_eq!(
        publish_proposal(
            store,
            gate,
            writer,
            proposal,
            Some(capsule),
            Interrupt::None,
            m
        )
        .unwrap_err(),
        expected
    );
    let delta = m.diff(&before);
    assert_eq!(
        (
            delta.owner_write_bytes,
            delta.tape_write_bytes,
            delta.retired_bytes
        ),
        (0, 0, 0)
    );
    assert!(!gate.dirty() && gate.staged().is_none());
}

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
    for value in [10u64, 20, 30, 40] {
        let row = capsule(1, name_for(a.high, suffix_value(value)), tag);
        submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        rows.push(row);
        tag += 1;
    }
    let old_reader = store.open_reader(&gate, &mut m).unwrap();
    let fresh_row = capsule(1, name_for(a.high, suffix_value(50)), tag);
    let prepared = build_proposal(&store, &gate, &fresh_row, &mut m).unwrap();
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
    let fresh = store.open_reader(&gate, &mut m).unwrap();
    assert!(
        lookup_name(&store, &gate, &fresh, rows[0].scope, &rows[0].name, &mut m)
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
    reject(
        &store,
        &gate,
        &mut writer,
        &prepared,
        &fresh_row,
        "old-proposal",
        &mut m,
    );
    submit(
        &store,
        &gate,
        &mut writer,
        &fresh_row,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    rows.push(fresh_row);
    tag += 1;
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let pin = gate.owner(a).unwrap();
    let path = store.owner_path(&pin);
    let saved = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "miss-owner"
    );
    assert!(lookup_ordinal(&store, &gate, &reader, 1, &mut m).is_ok());
    fs::write(&path, &saved).unwrap();
    let mut bad = saved.clone();
    bad[0] ^= 1;
    fs::write(&path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "owner-proof"
    );
    fs::write(&path, &saved).unwrap();
    let tape_path = dir.join("tape.bin");
    let tape_saved = fs::read(&tape_path).unwrap();
    let mut bad_tape = tape_saved.clone();
    bad_tape[17] ^= 1;
    fs::write(&tape_path, &bad_tape).unwrap();
    assert_eq!(
        lookup_ordinal(&store, &gate, &reader, 1, &mut m).unwrap_err(),
        "tape-seal"
    );
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "tape-seal"
    );
    fs::write(&tape_path, &tape_saved).unwrap();
    let attack = capsule(1, name_for(a.high, suffix_value(60)), tag);
    tag += 1;
    let base = build_proposal(&store, &gate, &attack, &mut m).unwrap();
    assert_eq!(base.kind, Kind::Insert);
    let pin_before = gate.owner(a).unwrap();
    let mut padded = base.clone();
    let file = &mut padded.file;
    file.raw.truncate(8 * file.chunks as usize);
    file.chunks *= 2;
    file.raw.resize(8 * file.chunks as usize, 0);
    let (tree, root_hash) = super::owner::build_tree(&file.raw, file.chunks);
    file.raw.extend(tree);
    file.root = root_hash;
    reject(
        &store,
        &gate,
        &mut writer,
        &padded,
        &attack,
        "owner-shape",
        &mut m,
    );
    let mut wrong_ordinal = attack;
    wrong_ordinal.position = gate.through();
    reject(
        &store,
        &gate,
        &mut writer,
        &base,
        &wrong_ordinal,
        "wrong-position",
        &mut m,
    );
    let mut wrong_prefix = base.clone();
    let mut owner = wrong_prefix.owner.clone();
    owner.high ^= 1;
    wrong_prefix.reseal(owner).unwrap();
    reject(
        &store,
        &gate,
        &mut writer,
        &wrong_prefix,
        &attack,
        "wrong-prefix",
        &mut m,
    );
    let mut omitted = base.clone();
    let mut owner = omitted.owner.clone();
    let leaf = owner.leaves.iter_mut().find(|l| l.count() > 1).unwrap();
    let at = leaf.slots.iter().position(Option::is_some).unwrap();
    leaf.slots[at] = None;
    omitted.reseal(owner).unwrap();
    reject(
        &store,
        &gate,
        &mut writer,
        &omitted,
        &attack,
        "omitted-member",
        &mut m,
    );
    let mut wrong_pos = base.clone();
    let mut owner = wrong_pos.owner.clone();
    let incoming = Prefix::suffix(&attack.name);
    'outer: for leaf in &mut owner.leaves {
        for slot in leaf.slots.iter_mut().flatten() {
            if slot.suffix != incoming {
                slot.ordinal += 1;
                break 'outer;
            }
        }
    }
    wrong_pos.reseal(owner).unwrap();
    reject(
        &store,
        &gate,
        &mut writer,
        &wrong_pos,
        &attack,
        "wrong-position",
        &mut m,
    );
    assert_eq!(gate.owner(a).unwrap(), pin_before);
    let res = publish_proposal(
        &store,
        &gate,
        &mut writer,
        &base,
        Some(&attack),
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(res.ordinal, rows.len() as u64 + 1);
    rows.push(attack);
    let before_switch = capsule(1, name_for(a.high, suffix_value(70)), tag);
    let proposal = build_proposal(&store, &gate, &before_switch, &mut m).unwrap();
    let old_pin = gate.owner(a).unwrap();
    let old_len = store.tape_lengths().unwrap();
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &proposal,
            Some(&before_switch),
            Interrupt::BeforeSwitch,
            &mut m
        )
        .unwrap_err(),
        "interrupted-before-switch"
    );
    assert!(gate.dirty() && gate.staged().is_some() && !gate.staged().unwrap().committed);
    assert_eq!(store.open_reader(&gate, &mut m).unwrap_err(), "dirty");
    let before = m.clone();
    let (store_r, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, Recovery::RolledBack);
    let rollback_delta = m.diff(&before);
    assert!(!gate.dirty() && gate.staged().is_none());
    assert_eq!(store_r.tape_lengths().unwrap(), old_len);
    assert_eq!(gate.owner(a).unwrap(), old_pin);
    let res = submit(
        &store_r,
        &gate,
        &mut writer,
        &before_switch,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(res.ordinal, rows.len() as u64 + 1);
    rows.push(before_switch);
    tag += 1;
    let after_switch = capsule(1, name_for(a.high, suffix_value(80)), tag);
    let proposal = build_proposal(&store_r, &gate, &after_switch, &mut m).unwrap();
    let old_reader2 = store_r.open_reader(&gate, &mut m).unwrap();
    let old_pin = gate.owner(a).unwrap();
    assert_eq!(
        publish_proposal(
            &store_r,
            &gate,
            &mut writer,
            &proposal,
            Some(&after_switch),
            Interrupt::AfterSwitch,
            &mut m
        )
        .unwrap_err(),
        "interrupted-after-switch"
    );
    assert!(gate.dirty() && gate.staged().unwrap().committed);
    let staged = gate.retained();
    assert_eq!(staged.staged_bytes, 220);
    let seal_path = dir.join("tape.seal");
    let saved_seals = fs::read(&seal_path).unwrap();
    let mut wrong = saved_seals.clone();
    *wrong.last_mut().unwrap() ^= 1;
    fs::write(&seal_path, &wrong).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).err(), Some("tape-seal"));
    assert!(gate.dirty() && store.owner_path(&old_pin).exists());
    wrong.pop();
    fs::write(&seal_path, wrong).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).err(), Some("partial tape"));
    assert!(gate.dirty());
    fs::write(&seal_path, saved_seals).unwrap();
    let before = m.clone();
    let (store_c, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, Recovery::ValidatedAfter);
    let commit_delta = m.diff(&before);
    assert!(!gate.dirty() && gate.staged().is_none());
    assert!(!store_c.owner_path(&old_pin).exists());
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
    rows.push(after_switch);
    check_all(&store_c, &gate, &rows, &mut oracle).unwrap();
    // Ninth admission refusal on an independent store.
    let adm_dir = root.join("admission");
    let mut am = Meter::default();
    let adm = Store::create(&adm_dir, &mut am).unwrap();
    let ag = adm.gate.clone();
    let mut aw = adm.open_writer(&ag, &mut am).unwrap();
    let admission_cap = capsule(1, name_for(0x6666_6666, suffix_value(90)), 1);
    reserve(&adm, &ag, &mut aw, 8, &mut am).unwrap();
    assert_eq!(ag.reserved(), 8);
    let before = am.clone();
    assert_eq!(
        reserve(&adm, &ag, &mut aw, 1, &mut am).unwrap_err(),
        "ninth"
    );
    let ninth_delta = am.diff(&before);
    assert_eq!(
        (ninth_delta.owner_write_bytes, ninth_delta.tape_write_bytes),
        (0, 0)
    );
    assert_eq!(ag.reserved(), 8);
    let before = am.clone();
    assert_eq!(
        submit(&adm, &ag, &mut aw, &admission_cap, Interrupt::None, &mut am).unwrap_err(),
        "ninth"
    );
    let submit_delta = am.diff(&before);
    assert_eq!(
        (
            submit_delta.owner_write_bytes,
            submit_delta.tape_write_bytes
        ),
        (0, 0)
    );
    assert_eq!(ag.through(), 0);
    release(&adm, &ag, &mut aw, 1, &mut am).unwrap();
    assert_eq!(ag.reserved(), 7);
    let res = submit(&adm, &ag, &mut aw, &admission_cap, Interrupt::None, &mut am).unwrap();
    assert_eq!(res.ordinal, 1);
    assert_eq!(ag.reserved(), 7);
    let adm_reader = adm.open_reader(&ag, &mut am).unwrap();
    let got = lookup_name(&adm, &ag, &adm_reader, 1, &admission_cap.name, &mut am)
        .unwrap()
        .unwrap();
    assert!(same(&got, &admission_cap));
    m.merge(&am);
    (
        m.clone(),
        json!({
            "permissions": {
                "old_proposal_refused":true,
                "revoked_denied": true,
                "old_reader_refused": "old-owner",
                "regranted_fresh_reader": true,
                "old_writer_refused": "old-owner",
                "fresh_writer_submit": true,
            },
            "missing_and_damage": {
                "missing_owner_lookup": "miss-owner",
                "tape_only_ordinal_ok": true,
                "damaged_owner": "owner-proof",
                "damaged_tape": "tape-seal",
            },
            "resealed_proposals": {
                "noncanonical_padding":true,
                "wrong_input_position":true,
                "wrong_prefix": true,
                "omitted_member": true,
                "wrong_position": true,
                "writes_before_selection": 0,
                "valid_then_selected": true,
            },
            "interrupted_insert": {
                "staged":staged,"bad_or_short_seal_refused":true,
                "before_recovery": "RolledBack",
                "before_delta": rollback_delta,
                "after_recovery": "ValidatedAfter",
                "after_delta": commit_delta,
                "stale_old_reader_refused": true,
            },
            "admission": {
                "reserved_at_eight": 8,
                "ninth_reserve_refused": true,
                "ninth_submit_refused": true,
                "ninth_delta": ninth_delta,
                "submit_while_reserved_delta": submit_delta,
                "release_one": 7,
                "submit_after_release": 1,
                "reserved_after_submit": 7,
                "admission_work": am,
            },
            "work": m.clone(),
            "oracle": oracle,
        }),
    )
}
