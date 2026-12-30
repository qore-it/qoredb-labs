//! Acceptance scenarios and explicit assertions for the Shuttle file trial.
use super::codec::{Capsule, map_name};
use super::data;
use super::files::{Meter, Recovery, Store, leaf_path, load_leaf, tape_lengths, tape_path};
use super::format::{ANSWER, B, MAX_LEAVES, Name, sha256};
use super::gate::{Gate, Reader, Writer};
use super::lookup::{lookup, lookup_ordinal};
use super::update::{Interrupt, submit};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(super) fn seq_name(scope: u8, value: u128) -> Name {
    let mut out = [0u8; 16];
    out[0] = scope;
    let raw = value.to_be_bytes();
    out[1..].copy_from_slice(&raw[1..]);
    out
}

fn full_name(scope: u8, tail: [u8; 15]) -> Name {
    let mut out = [0u8; 16];
    out[0] = scope;
    out[1..].copy_from_slice(&tail);
    out
}

pub(super) fn content_eq(a: &Capsule, b: &Capsule) -> bool {
    a.scope == b.scope
        && a.name == b.name
        && a.intent == b.intent
        && a.origin == b.origin
        && a.events == b.events
        && a.conflict == b.conflict
}

pub(super) fn capsule(name: Name, tag: u64) -> Capsule {
    let mut intent = [0u8; 32];
    intent[..8].copy_from_slice(&tag.to_le_bytes());
    let mut origin = [0u8; 40];
    origin[..8].copy_from_slice(&tag.to_le_bytes());
    Capsule {
        scope: name[0],
        name,
        intent,
        origin,
        position: 0,
        events: (tag & 0xffff) as u16,
        conflict: [0; 5],
    }
}

pub(super) fn config(store: &Store, gate: &Gate, m: &mut Meter) -> (Writer, Reader) {
    let writer = store.open_writer(gate, m).unwrap();
    let reader = store.open_reader(gate, m).unwrap();
    (writer, reader)
}

pub(super) fn delta(m: &Meter, before: &Meter) -> Meter {
    m.diff(before)
}

pub(super) fn insert_all(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    rows: &[Capsule],
    m: &mut Meter,
) -> Vec<u64> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let result = submit(store, gate, writer, row, Interrupt::None, m).unwrap();
        assert!(!result.replay);
        out.push(result.ordinal);
    }
    out
}

pub(super) fn ordinary(
    root: &Path,
    rows: &[Capsule],
    fixture: &data::Fixture,
    heads: (u64, u64),
) -> (Meter, Value) {
    let dir = root.join("ordinary");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let (mut writer, _) = config(&store, &gate, &mut m);
    let mut ordinals = insert_all(&store, &gate, &mut writer, &rows[..51], &mut m);
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let name = rows[51].name;
    assert!(
        lookup(&store, &gate, &reader, &name, &mut m)
            .unwrap()
            .is_none()
    );
    let heads_at = |end: usize| {
        let seq = |s| {
            rows[..end]
                .iter()
                .filter(|c| c.scope == s)
                .map(|c| u64::from_le_bytes(c.origin[16..24].try_into().unwrap()))
                .max()
                .unwrap()
        };
        (seq(1), seq(2))
    };
    ordinals.extend(insert_all(
        &store,
        &gate,
        &mut writer,
        &rows[51..52],
        &mut m,
    ));
    assert_eq!((heads_at(51), heads_at(52)), (heads, heads));
    assert_eq!(
        lookup(&store, &gate, &reader, &name, &mut m),
        Err("stale-selector")
    );
    let after = store.open_reader(&gate, &mut m).unwrap();
    assert_eq!(
        lookup(&store, &gate, &after, &name, &mut m),
        Ok(Some(rows[51]))
    );
    ordinals.extend(insert_all(&store, &gate, &mut writer, &rows[52..], &mut m));
    assert_eq!(ordinals, (1..=rows.len() as u64).collect::<Vec<_>>());
    let updates = m.clone();
    let (selector, _) = store.selector(&mut m).unwrap();
    assert_eq!(selector.through, rows.len() as u64);
    assert!(selector.leaves.len() <= MAX_LEAVES && selector.leaves.len() >= 2);
    let (records, seals) = tape_lengths(&dir).unwrap();
    assert_eq!((records, seals), (rows.len() as u64, rows.len() as u64));
    assert_eq!(
        fs::metadata(tape_path(&dir)).unwrap().len(),
        rows.len() as u64 * ANSWER as u64
    );
    let mut unsorted = 0u64;
    for desc in &selector.leaves {
        let data = load_leaf(&dir, desc, &mut m).unwrap();
        let names: Vec<Name> = data.slots.iter().flatten().map(|s| s.name).collect();
        if names.windows(2).any(|w| w[0] > w[1]) {
            unsorted += 1;
        }
    }
    assert!(unsorted > 0, "physical slots should remain unsorted");
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let mut forward = 0u64;
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup(&store, &gate, &reader, &row.name, &mut m)
            .unwrap()
            .unwrap();
        assert_eq!(got, *row);
        assert_eq!(got.position, idx as u64 + 1);
        let reverse = lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut m).unwrap();
        assert_eq!(reverse, *row);
        forward += 1;
    }
    let negative = seq_name(1, 999_999_999_999);
    let before = m.clone();
    assert!(
        lookup(&store, &gate, &reader, &negative, &mut m)
            .unwrap()
            .is_none()
    );
    let neg_delta = delta(&m, &before);
    assert_eq!(neg_delta.data_read_bytes, (B * 16) as u64);
    assert_eq!(neg_delta.tape_read_bytes, 0);
    assert_eq!(neg_delta.tape_reads, 0);
    let mut shared = 0u64;
    let mut by_suffix: BTreeMap<[u8; 15], (Option<Capsule>, Option<Capsule>)> = BTreeMap::new();
    for row in rows {
        let suffix: [u8; 15] = row.name[1..].try_into().unwrap();
        let entry = by_suffix.entry(suffix).or_default();
        match row.scope {
            1 => entry.0 = Some(*row),
            2 => entry.1 = Some(*row),
            _ => {}
        }
    }
    for (left, right) in by_suffix.values().filter_map(|(a, b)| Some(((*a)?, (*b)?))) {
        assert_eq!(left.name[1..], right.name[1..]);
        assert_ne!(left.scope, right.scope);
        let a = lookup(&store, &gate, &reader, &left.name, &mut m)
            .unwrap()
            .unwrap();
        let b = lookup(&store, &gate, &reader, &right.name, &mut m)
            .unwrap()
            .unwrap();
        assert_eq!(a, left);
        assert_eq!(b, right);
        assert_ne!(a.position, b.position);
        shared += 1;
    }
    assert_eq!(shared as usize, fixture.shared_ids);
    let ro = rows[51];
    assert_eq!(ro.name, map_name("rq/0036", false).unwrap());
    let ro_seq = u64::from_le_bytes(ro.origin[16..24].try_into().unwrap());
    assert_eq!((ro_seq, ro.events), (0, 0));
    assert_eq!(heads, (32, 20));
    let before = m.clone();
    let mut changed = rows[0];
    changed.intent[0] ^= 1;
    assert_eq!(
        submit(
            &store,
            &gate,
            &mut writer,
            &changed,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "changed-intent"
    );
    let conflict_delta = delta(&m, &before);
    assert_eq!(
        (
            conflict_delta.data_write_bytes,
            conflict_delta.tape_write_bytes,
            conflict_delta.directory_write_bytes
        ),
        (0, 0, 0)
    );
    let before = m.clone();
    let replay = submit(
        &store,
        &gate,
        &mut writer,
        &rows[0],
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert!(replay.replay && replay.ordinal == 1);
    let replay_delta = delta(&m, &before);
    assert_eq!(
        (
            replay_delta.data_write_bytes,
            replay_delta.tape_write_bytes,
            replay_delta.directory_write_bytes
        ),
        (0, 0, 0)
    );
    let digest_before = store.selector(&mut m).unwrap().1;
    let _ = writer;
    drop(store);
    let before = m.clone();
    let (store, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, Recovery::Clean);
    let cold_delta = delta(&m, &before);
    assert_eq!(
        (cold_delta.data_read_bytes, cold_delta.tape_read_bytes),
        (0, 0)
    );
    let reader = store.open_reader(&gate, &mut m).unwrap();
    assert_eq!(reader.digest, digest_before);
    for idx in 1..=rows.len() as u64 {
        assert_eq!(
            lookup_ordinal(&store, &gate, &reader, idx, &mut m).unwrap(),
            rows[idx as usize - 1]
        );
        let row = rows[idx as usize - 1];
        assert_eq!(
            lookup(&store, &gate, &reader, &row.name, &mut m),
            Ok(Some(row))
        );
    }
    assert!(
        lookup(&store, &gate, &reader, &negative, &mut m)
            .unwrap()
            .is_none()
    );
    (
        m,
        json!({
            "rows": rows.len(),
            "updates":updates,"negative_work":neg_delta,"stale_miss_at_52":true,
            "payload_bytes": fixture.payload_bytes,
            "nonwrites": fixture.nonwrites,
            "shared_main_side_ids": shared,
            "exact_retries": fixture.exact_retries,
            "changed_intents_refused": fixture.changed_refused,
            "heads": {"main": heads.0, "side": heads.1},
            "leaf_count": selector.leaves.len(),
            "unsorted_leaves": unsorted,
            "tape_records": records,
            "forward_reverse": forward * 2,
            "negative_ordinal_reads": 0,
            "read_only_52_sequence": ro_seq
        }),
    )
}

pub(super) fn forced(root: &Path) -> (Meter, Value) {
    let dir = root.join("forced");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let (mut writer, _) = config(&store, &gate, &mut m);
    let mut rows = Vec::new();
    let values = [10u128, 20, 30, 40, 50, 60, 70, 80];
    for v in values {
        rows.push(capsule(seq_name(1, v), v as u64));
    }
    insert_all(&store, &gate, &mut writer, &rows, &mut m);
    let before = m.clone();
    let one = capsule(seq_name(1, 100), 100);
    insert_all(&store, &gate, &mut writer, &[one], &mut m);
    let d1 = delta(&m, &before);
    assert_eq!(d1.new_siblings, 1);
    assert_eq!(d1.pass_incoming, 1);
    assert_eq!(d1.data_write_bytes, 0);
    rows.push(one);
    for v in [110u128, 120, 130, 140, 150, 160, 170] {
        let c = capsule(seq_name(1, v), v as u64);
        insert_all(&store, &gate, &mut writer, &[c], &mut m);
        rows.push(c);
    }
    let before = m.clone();
    let fifteen = capsule(seq_name(1, 15), 15);
    insert_all(&store, &gate, &mut writer, &[fifteen], &mut m);
    let d2 = delta(&m, &before);
    assert_eq!(d2.new_siblings, 1);
    rows.push(fifteen);
    let before = m.clone();
    let thirty_five = capsule(seq_name(1, 35), 35);
    insert_all(&store, &gate, &mut writer, &[thirty_five], &mut m);
    let d3 = delta(&m, &before);
    assert_eq!(d3.carry_right, 1);
    rows.push(thirty_five);
    let before = m.clone();
    let hundred_five = capsule(seq_name(1, 105), 105);
    insert_all(&store, &gate, &mut writer, &[hundred_five], &mut m);
    let d4 = delta(&m, &before);
    assert_eq!(d4.carry_left, 1);
    rows.push(hundred_five);
    let before = m.clone();
    let sixty_five = capsule(seq_name(1, 65), 65);
    insert_all(&store, &gate, &mut writer, &[sixty_five], &mut m);
    let d5 = delta(&m, &before);
    assert!(d5.pass_incoming >= 1);
    assert_eq!(d5.data_write_bytes, 24); // source passed, only target slot written
    rows.push(sixty_five);
    for v in [66u128, 67, 68, 69, 200] {
        let c = capsule(seq_name(1, v), v as u64);
        insert_all(&store, &gate, &mut writer, &[c], &mut m);
        rows.push(c);
    }
    let (selector, _) = store.selector(&mut m).unwrap();
    assert!(selector.leaves.len() >= 4);
    let far = selector.leaves.last().unwrap().id;
    let far_path = leaf_path(&dir, far);
    let saved = fs::read(&far_path).unwrap();
    fs::remove_file(&far_path).unwrap();
    let before = m.clone();
    let five = capsule(seq_name(1, 5), 5);
    let submitted = submit(&store, &gate, &mut writer, &five, Interrupt::None, &mut m).unwrap();
    let withheld_delta = delta(&m, &before);
    assert_eq!(submitted.ordinal, rows.len() as u64 + 1);
    assert!(withheld_delta.data_write_bytes > 0);
    assert_eq!(submitted.stats.new_siblings, 1);
    assert!(!submitted.validation.touched.contains(&far));
    fs::write(&far_path, saved).unwrap();
    rows.push(five);
    let far_name = seq_name(1, 200);
    let far_reader = store.open_reader(&gate, &mut m).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &far_reader, &far_name, &mut m)
            .unwrap()
            .unwrap(),
        &capsule(far_name, 200)
    ));
    // Every forced row is checked in both directions.
    let reader = store.open_reader(&gate, &mut m).unwrap();
    for (idx, row) in rows.iter().enumerate() {
        assert!(content_eq(
            &lookup(&store, &gate, &reader, &row.name, &mut m)
                .unwrap()
                .unwrap(),
            row
        ));
        assert!(content_eq(
            &lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut m).unwrap(),
            row
        ));
    }
    // Full-width names exercise all 16 bytes and both extremes.
    let mut fulls = vec![
        full_name(1, [0u8; 15]),
        full_name(1, [0xffu8; 15]),
        full_name(2, [0u8; 15]),
        full_name(2, [0xffu8; 15]),
    ];
    for seed in 1..=10u8 {
        let mut tail = [0u8; 15];
        let digest = sha256(&[seed]);
        for (i, slot) in tail.iter_mut().enumerate() {
            *slot = digest[i % 32] ^ seed ^ (i as u8).wrapping_mul(17);
        }
        fulls.push(full_name(1 + (seed & 1), tail));
    }
    for (i, name) in fulls.iter().enumerate() {
        let c = capsule(*name, 1000 + i as u64);
        submit(&store, &gate, &mut writer, &c, Interrupt::None, &mut m).unwrap();
    }
    let reader = store.open_reader(&gate, &mut m).unwrap();
    for (i, name) in fulls.iter().enumerate() {
        let got = lookup(&store, &gate, &reader, name, &mut m)
            .unwrap()
            .unwrap();
        assert!(content_eq(&got, &capsule(*name, 1000 + i as u64)));
    }
    let (selector, _) = store.selector(&mut m).unwrap();
    (
        m,
        json!({
            "carry_right": d3.carry_right,
            "carry_left": d4.carry_left,
            "new_siblings": d1.new_siblings + d2.new_siblings,
            "pass_incoming": d1.pass_incoming + d5.pass_incoming,
            "withheld_far_leaf": true,
            "full_width_names": fulls.len(),
            "leaf_count": selector.leaves.len(),
            "rows": rows.len()
        }),
    )
}
