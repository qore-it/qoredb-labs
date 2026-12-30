//! Ordinary 107-decision fixture through owner-scoped COW updates.
use super::codec::{Capsule, map_name};
use super::data;
use super::format::Suffix;
use super::gate::Meter;
use super::lookup::{lookup_name, lookup_ordinal};
use super::route::{Interrupt, submit};
use super::store::Store;
use super::support::check_all;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub fn run(
    root: &Path,
    rows: &[Capsule],
    fixture: &data::Fixture,
    heads: (u64, u64),
) -> (Meter, Value) {
    let dir = root.join("ordinary");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let mut peak = 0;
    for (idx, row) in rows[..51].iter().enumerate() {
        let before = m.replacement_overlap_bytes;
        let res = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        peak = peak.max(m.replacement_overlap_bytes - before);
        assert_eq!((res.ordinal, res.replay), (idx as u64 + 1, false));
    }
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let pending = rows[51];
    assert!(
        lookup_name(&store, &gate, &reader, pending.scope, &pending.name, &mut m)
            .unwrap()
            .is_none()
    );
    let before = m.replacement_overlap_bytes;
    let res = submit(
        &store,
        &gate,
        &mut writer,
        &pending,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    peak = peak.max(m.replacement_overlap_bytes - before);
    assert_eq!((res.ordinal, res.replay), (52, false));
    let heads_at = |end: usize| {
        let seq = |scope: u8| {
            rows[..end]
                .iter()
                .filter(|c| c.scope == scope)
                .map(|c| u64::from_le_bytes(c.origin[16..24].try_into().unwrap()))
                .max()
                .unwrap()
        };
        (seq(1), seq(2))
    };
    assert_eq!((heads_at(51), heads_at(52)), (heads, heads));
    assert_eq!(
        lookup_name(&store, &gate, &reader, pending.scope, &pending.name, &mut m),
        Err("stale-selector")
    );
    let after = store.open_reader(&gate, &mut m).unwrap();
    let got = lookup_name(&store, &gate, &after, pending.scope, &pending.name, &mut m)
        .unwrap()
        .unwrap();
    assert!(super::support::same(&got, &pending));
    for (offset, row) in rows[52..].iter().enumerate() {
        let before = m.replacement_overlap_bytes;
        let res = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        peak = peak.max(m.replacement_overlap_bytes - before);
        assert_eq!((res.ordinal, res.replay), (offset as u64 + 53, false));
    }
    let updates = m.clone();
    assert_eq!(
        updates.owner_writes,
        updates.retired_files + gate.owners_count() as u64
    );
    assert_eq!(updates.owner_write_bytes, updates.owner_readback_bytes);
    assert_eq!(
        updates.owner_write_bytes - updates.retired_bytes,
        gate.pins().iter().map(|(_, pin)| pin.bytes).sum::<u64>()
    );
    assert!(gate.owners_count() >= 2);
    assert_eq!(
        store.tape_lengths().unwrap(),
        (rows.len() as u64, rows.len() as u64)
    );
    assert_eq!(
        fs::metadata(dir.join("tape.bin")).unwrap().len(),
        rows.len() as u64 * 96
    );
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let mut forward = 0u64;
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut m)
            .unwrap()
            .unwrap();
        assert!(super::support::same(&got, row));
        assert_eq!(got.position, idx as u64 + 1);
        let reverse = lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut m).unwrap();
        assert!(super::support::same(&reverse, row));
        forward += 1;
    }
    let empty_name = [0xdeu8, 0xad, 0xbe, 0xef, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert!(rows.iter().all(|c| c.name != empty_name));
    let before = m.clone();
    assert!(
        lookup_name(&store, &gate, &reader, 1, &empty_name, &mut m)
            .unwrap()
            .is_none()
    );
    let empty_delta = m.diff(&before);
    assert_eq!(
        (
            empty_delta.header_read_bytes,
            empty_delta.owner_read_bytes,
            empty_delta.tape_read_bytes
        ),
        (0, 0, 0)
    );
    let mut populated = rows[0].name;
    populated[4..].copy_from_slice(&[0xee; 12]);
    assert!(rows.iter().all(|c| c.name != populated || c.scope != 1));
    let before = m.clone();
    assert!(
        lookup_name(&store, &gate, &reader, 1, &populated, &mut m)
            .unwrap()
            .is_none()
    );
    let negative_work = m.diff(&before);
    assert_eq!(negative_work.name_line_bytes, 112);
    assert!(negative_work.proof_read_bytes < negative_work.unshared_proof_bytes);
    assert_eq!(
        (
            negative_work.position_line_bytes,
            negative_work.tape_read_bytes
        ),
        (0, 0)
    );
    assert!(
        negative_work.name_line_bytes > 0
            && negative_work.proof_read_bytes > 0
            && negative_work.header_read_bytes > 0
    );
    let mut shared = 0u64;
    let mut by_suffix: BTreeMap<Suffix, (Option<Capsule>, Option<Capsule>)> = BTreeMap::new();
    for row in rows {
        let suffix: Suffix = row.name[4..].try_into().unwrap();
        let entry = by_suffix.entry(suffix).or_default();
        if row.scope == 1 {
            entry.0 = Some(*row);
        } else {
            entry.1 = Some(*row);
        }
    }
    for (left, right) in by_suffix.values().filter_map(|(a, b)| Some(((*a)?, (*b)?))) {
        assert_eq!(left.name[4..], right.name[4..]);
        assert_ne!(left.scope, right.scope);
        let a = lookup_name(&store, &gate, &reader, left.scope, &left.name, &mut m)
            .unwrap()
            .unwrap();
        let b = lookup_name(&store, &gate, &reader, right.scope, &right.name, &mut m)
            .unwrap()
            .unwrap();
        assert!(super::support::same(&a, &left) && super::support::same(&b, &right));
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
    let mut retries = 0;
    let mut refused = 0;
    for row in rows {
        let mut changed = *row;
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
        refused += 1;
        let replay = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        assert!(replay.replay && replay.ordinal == row.position);
        retries += 1;
    }
    assert_eq!(
        (retries, refused),
        (fixture.exact_retries, fixture.changed_refused)
    );
    let replay_delta = m.diff(&before);
    assert_eq!(
        (
            replay_delta.owner_write_bytes,
            replay_delta.tape_write_bytes,
            replay_delta.retired_bytes
        ),
        (0, 0, 0)
    );
    let pins = gate.pins();
    for (_, pin) in &pins {
        let path = store.owner_path(pin);
        let backup = path.with_extension("off");
        fs::rename(&path, &backup).unwrap();
    }
    assert_eq!(
        lookup_name(&store, &gate, &reader, 1, &populated, &mut m),
        Err("miss-owner")
    );
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).unwrap_err(),
        "miss-owner"
    );
    let mut tape_only = 0u64;
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut m).unwrap();
        assert!(super::support::same(&got, row));
        tape_only += 1;
    }
    for (_, pin) in &pins {
        let path = store.owner_path(pin);
        fs::rename(path.with_extension("off"), &path).unwrap();
    }
    assert!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m)
            .unwrap()
            .is_some()
    );
    let _ = reader;
    let _ = writer;
    drop(store);
    let before = m.clone();
    let (store, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, super::gate::Recovery::Clean);
    let cold = m.diff(&before);
    assert_eq!((cold.owner_reads, cold.tape_reads), (0, 0));
    check_all(&store, &gate, rows, &mut m).unwrap();
    let retained = gate.retained();
    (
        m,
        json!({
            "rows": rows.len(),
            "updates": updates,
            "peak_owner_pair_bytes":peak,
            "empty_negative_work": empty_delta,
            "negative_work": negative_work,
            "stale_miss_at_52": true,
            "payload_bytes": fixture.payload_bytes,
            "nonwrites": fixture.nonwrites,
            "shared_main_side_ids": shared,
            "exact_retries": retries,
            "changed_intents_refused": refused,
            "retry_work":replay_delta,
            "heads": {"main": heads.0, "side": heads.1},
            "owners": gate.owners_count(),
            "tape_records": rows.len(),
            "forward_reverse": forward * 2,
            "forward_after_cold_reopen": rows.len(),
            "tape_only_replays": tape_only,
            "negative_ordinal_reads": negative_work.position_lines_read,
            "read_only_52_sequence": ro_seq,
            "gate_retained": retained,
        }),
    )
}
