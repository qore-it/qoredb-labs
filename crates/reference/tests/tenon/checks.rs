//! Ordinary 107-decision run, format checks, scoped edges and Pitch witnesses.
use super::codec::Capsule;
use super::data;
use super::format::{
    B, FileKind, Leaf, LeafPin, MAX_GROUP, MAX_LEAVES, Pivot, PivotFile, Prefix, RES, RES_HEADER,
    ResidualFile, SLOT_BYTES, Slot, Suffix, validate_route,
};
use super::gate::Meter;
use super::lookup::{lookup_name, lookup_ordinal};
use super::route::{Interrupt, submit};
use super::store::Store;
use super::support::{capsule, check_all, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub fn ordinary(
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
    let mut peak = 0u64;
    for (idx, row) in rows[..51].iter().enumerate() {
        let before = m.replacement_overlap_bytes;
        let res = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        peak = peak.max(m.replacement_overlap_bytes - before);
        assert_eq!((res.ordinal, res.replay), (idx as u64 + 1, false));
    }
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let pending = rows[51];
    let heads_at = |n: usize| {
        let max = |scope| {
            rows[..n]
                .iter()
                .filter(|r| r.scope == scope)
                .map(|r| u64::from_le_bytes(r.origin[16..24].try_into().unwrap()))
                .max()
                .unwrap()
        };
        (max(1), max(2))
    };
    assert_eq!((heads_at(51), heads_at(52)), (heads, heads));
    assert_eq!((pending.events, pending.conflict), (0, [0; 5]));
    assert!(
        lookup_name(&store, &gate, &reader, pending.scope, &pending.name, &mut m)
            .unwrap()
            .is_none()
    );
    let overlap = m.replacement_overlap_bytes;
    let res = submit(
        &store,
        &gate,
        &mut writer,
        &pending,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!((res.ordinal, res.replay), (52, false));
    peak = peak.max(m.replacement_overlap_bytes - overlap);
    assert_eq!(
        lookup_name(&store, &gate, &reader, pending.scope, &pending.name, &mut m),
        Err("stale-selector")
    );
    let after = store.open_reader(&gate, &mut m).unwrap();
    let got = lookup_name(&store, &gate, &after, pending.scope, &pending.name, &mut m)
        .unwrap()
        .unwrap();
    assert!(same(&got, &pending));
    for (offset, row) in rows[52..].iter().enumerate() {
        let before = m.replacement_overlap_bytes;
        let res = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        peak = peak.max(m.replacement_overlap_bytes - before);
        assert_eq!((res.ordinal, res.replay), (offset as u64 + 53, false));
    }
    let updates = m.clone();
    assert_eq!(updates.pivot_write_bytes, updates.pivot_readback_bytes);
    assert_eq!(
        updates.residual_write_bytes,
        updates.residual_readback_bytes
    );
    assert_eq!(updates.tape_write_bytes, updates.tape_readback_bytes);
    assert_eq!(
        store.tape_lengths().unwrap(),
        (rows.len() as u64, rows.len() as u64)
    );
    assert_eq!(
        fs::metadata(dir.join("tape.bin")).unwrap().len(),
        rows.len() as u64 * 96
    );
    let reader = store.open_reader(&gate, &mut m).unwrap();
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut m)
            .unwrap()
            .unwrap();
        assert!(same(&got, row));
        assert_eq!(got.position, idx as u64 + 1);
        let reverse = lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut m).unwrap();
        assert!(same(&reverse, row));
    }
    let empty_name = name_for(0xdead_beef, suffix_value(0));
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
            empty_delta.lookup_pivot_reads,
            empty_delta.lookup_residual_reads,
            empty_delta.tape_reads
        ),
        (0, 0, 0)
    );
    let mut absent_name = rows[0].name;
    absent_name[4..].copy_from_slice(&[0xee; 12]);
    assert!(rows.iter().all(|c| c.name != absent_name || c.scope != 1));
    let before = m.clone();
    assert!(
        lookup_name(&store, &gate, &reader, 1, &absent_name, &mut m)
            .unwrap()
            .is_none()
    );
    let negative_delta = m.diff(&before);
    assert_eq!(negative_delta.tape_read_bytes, 0);
    assert!(negative_delta.lookup_pivot_reads > 0);
    assert!(
        negative_delta.lookup_pivot_bytes > 0
            && negative_delta.lookup_residual_bytes > 0
            && negative_delta.proof_read_bytes == 0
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
        let a = lookup_name(&store, &gate, &reader, left.scope, &left.name, &mut m)
            .unwrap()
            .unwrap();
        let b = lookup_name(&store, &gate, &reader, right.scope, &right.name, &mut m)
            .unwrap()
            .unwrap();
        assert!(same(&a, &left) && same(&b, &right));
        shared += 1;
    }
    assert_eq!(shared as usize, fixture.shared_ids);
    let before = m.clone();
    let mut retries = 0u64;
    let mut refused = 0u64;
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
        (fixture.exact_retries as u64, fixture.changed_refused as u64)
    );
    let retry_delta = m.diff(&before);
    assert_eq!(
        (
            retry_delta.pivot_write_bytes,
            retry_delta.residual_write_bytes,
            retry_delta.tape_write_bytes,
            retry_delta.retired_bytes
        ),
        (0, 0, 0, 0)
    );
    let route_count = gate.route_count();
    let pins: Vec<_> = gate
        .routes()
        .values()
        .flat_map(|route| {
            route.iter().flat_map(|leaf| {
                let mut out = vec![leaf.pivot_pin.clone()];
                if let Some(pin) = &leaf.residual_pin {
                    out.push(pin.clone());
                }
                out
            })
        })
        .collect();
    let mut backups = Vec::new();
    for pin in &pins {
        let path = store.path(pin);
        let backup = path.with_extension("off");
        fs::rename(&path, &backup).unwrap();
        backups.push((path, backup));
    }
    assert!(lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m).is_err());
    let mut tape_only = 0u64;
    for idx in 1..=rows.len() as u64 {
        let got = lookup_ordinal(&store, &gate, &reader, idx, &mut m).unwrap();
        assert!(same(&got, &rows[idx as usize - 1]));
        tape_only += 1;
    }
    for (path, backup) in backups {
        fs::rename(backup, path).unwrap();
    }
    assert!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m)
            .unwrap()
            .is_some()
    );
    drop(store);
    let before = m.clone();
    let (store, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, super::gate::Recovery::Clean);
    let cold = m.diff(&before);
    assert_eq!(
        (
            cold.lookup_pivot_reads,
            cold.lookup_residual_reads,
            cold.tape_reads
        ),
        (0, 0, 0)
    );
    check_all(&store, &gate, rows, &mut m).unwrap();
    let retained = gate.retained();
    let mut files = 0usize;
    for entry in fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if name != "tape.bin" && name != "tape.seal" {
            files += 1;
        }
    }
    assert_eq!(files, retained.pivot_pins + retained.residual_pins);
    (
        m,
        json!({
            "rows": rows.len(),
            "updates": updates,
            "peak_overlap_bytes": peak,
            "empty_negative_work": empty_delta,
            "negative_work": negative_delta,
            "read_only_52_sequence": u64::from_le_bytes(rows[51].origin[16..24].try_into().unwrap()),
            "heads": {"main": heads.0, "side": heads.1},
            "shared_main_side_ids": shared,
            "exact_retries": retries,
            "changed_intents_refused": refused,
            "retry_work": retry_delta,
            "tape_only_replays": tape_only,
            "routes": route_count,
            "selected_files": files,
            "cold_reopen_reads": cold,
            "retained": retained,
        }),
    )
}

pub(super) fn format_checks() -> (Meter, Value) {
    let m = Meter::default();
    let prefix = Prefix {
        scope: 1,
        high: 0xffff_ffff,
    };
    let pivot = Pivot {
        suffix: [0xff; 12],
        ordinal: u64::MAX,
    };
    let mut leaf = Leaf::new(1, pivot);
    leaf.residuals[0] = Some(Slot {
        suffix: [0xff; 12],
        ordinal: 2,
    });
    assert!(leaf.validate() == Err("misplaced-boundary"));
    let mut leaf = Leaf::new(
        1,
        Pivot {
            suffix: [0; 12],
            ordinal: 1,
        },
    );
    leaf.residuals[0] = Some(Slot {
        suffix: suffix_value(5),
        ordinal: u64::MAX,
    });
    leaf.residuals[1] = Some(Slot {
        suffix: suffix_value(9),
        ordinal: 3,
    });
    assert!(leaf.validate().is_ok());
    let pivot_file = PivotFile {
        scope: prefix.scope,
        high: prefix.high,
        id: leaf.id,
        generation: 1,
        pivot: leaf.pivot,
    };
    let praw = pivot_file.encode();
    assert_eq!(praw.len(), 64);
    assert_eq!(PivotFile::decode(&praw).unwrap(), pivot_file);
    let residual_file = ResidualFile {
        scope: prefix.scope,
        high: prefix.high,
        id: leaf.id,
        generation: 1,
        slots: leaf.residuals.iter().flatten().copied().collect(),
    };
    let rraw = residual_file.encode().unwrap();
    assert_eq!(rraw.len(), RES_HEADER + 2 * SLOT_BYTES);
    assert_eq!(ResidualFile::decode(&rraw).unwrap(), residual_file);
    let mut bad = rraw.clone();
    bad[15] = 1;
    assert!(ResidualFile::decode(&bad) == Err("residual-length"));
    let mut pad = praw;
    pad[63] = 1;
    assert!(PivotFile::decode(&pad) == Err("pivot-padding"));
    let mut dup = residual_file.clone();
    dup.slots[1] = dup.slots[0];
    assert!(dup.encode() == Err("duplicate-member"));
    let zero = Pivot {
        suffix: [0; 12],
        ordinal: 0,
    };
    assert!(zero.validate() == Err("zero-ordinal"));
    assert_eq!(
        (B, RES, MAX_LEAVES, MAX_GROUP, RES_HEADER, SLOT_BYTES),
        (8, 7, 64, 8, 32, 20)
    );
    let pins: Vec<LeafPin> = (1..=MAX_LEAVES as u16)
        .map(|id| {
            let raw = PivotFile {
                scope: prefix.scope,
                high: prefix.high,
                id,
                generation: 1,
                pivot: Pivot {
                    suffix: suffix_value(id as u64),
                    ordinal: id as u64,
                },
            }
            .encode()
            .to_vec();
            let pin = super::format::make_pin(FileKind::Pivot, prefix, id, 1, &raw);
            LeafPin {
                id,
                pivot: Pivot {
                    suffix: suffix_value(id as u64),
                    ordinal: id as u64,
                },
                residual_count: 0,
                pivot_pin: pin,
                residual_pin: None,
            }
        })
        .collect();
    assert!(validate_route(prefix, &pins).is_ok());
    let mut over = pins.clone();
    let extra_id = MAX_LEAVES as u16 + 1;
    let raw = PivotFile {
        scope: prefix.scope,
        high: prefix.high,
        id: extra_id,
        generation: 1,
        pivot: Pivot {
            suffix: suffix_value(1000),
            ordinal: 1000,
        },
    }
    .encode()
    .to_vec();
    over.push(LeafPin {
        id: extra_id,
        pivot: Pivot {
            suffix: suffix_value(1000),
            ordinal: 1000,
        },
        residual_count: 0,
        pivot_pin: super::format::make_pin(FileKind::Pivot, prefix, extra_id, 1, &raw),
        residual_pin: None,
    });
    assert!(validate_route(prefix, &over) == Err("leaf cap"));
    assert_eq!(validate_route(prefix, &over[MAX_LEAVES..]), Err("leaf-id"));
    (
        m,
        json!({
            "pivot_bytes": 64,
            "residual_header": RES_HEADER,
            "residual_slot": SLOT_BYTES,
            "residual_max_bytes": RES_HEADER + RES * SLOT_BYTES,
            "residual_slots": RES,
            "max_group": MAX_GROUP,
            "max_leaves": MAX_LEAVES,
            "max_members": B * MAX_LEAVES,
            "zero_ordinal_rejected": true,
            "max_u64_ordinal_ok": true,
            "duplicate_rejected": true,
            "misplaced_rejected": true,
            "noncanonical_padding_rejected": true,
            "route_64_accepted_65_refused": true,
        }),
    )
}

pub(super) fn scoped_cases(root: &Path) -> (Meter, Value) {
    let dir = root.join("scoped");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let mut rows = Vec::new();
    let mut tag = 1u64;
    let same_suffix = [0xaau8; 12];
    let specs = [
        (1u8, 0u32, [0u8; 12]),
        (2, 0, [0u8; 12]),
        (1, u32::MAX, [0xffu8; 12]),
        (2, u32::MAX, [0xffu8; 12]),
        (1, 1, same_suffix),
        (1, 2, same_suffix),
        (2, 1, same_suffix),
        (2, 2, same_suffix),
    ];
    for (scope, high, suffix) in specs {
        let row = capsule(scope, name_for(high, suffix), tag);
        let res = submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        assert_eq!(res.ordinal, tag);
        rows.push(row);
        tag += 1;
    }
    let mut suffix_counts: BTreeMap<Suffix, usize> = BTreeMap::new();
    for row in &rows {
        *suffix_counts
            .entry(row.name[4..].try_into().unwrap())
            .or_default() += 1;
    }
    assert_eq!(*suffix_counts.get(&same_suffix).unwrap(), 4);
    check_all(&store, &gate, &rows, &mut m).unwrap();
    let head = Prefix { scope: 1, high: 8 };
    for v in [100u64, 200, 300, 50] {
        let row = capsule(1, name_for(head.high, suffix_value(v)), tag);
        submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        rows.push(row);
        tag += 1;
    }
    let route = gate.route(head).unwrap();
    assert_eq!(route[0].pivot.suffix, suffix_value(50));
    let births = Prefix { scope: 1, high: 9 };
    let before = m.clone();
    for v in 1..=32u64 {
        let row = capsule(1, name_for(births.high, suffix_value(v)), tag);
        submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        rows.push(row);
        tag += 1;
    }
    let birth_delta = m.diff(&before);
    let birth_route = gate.route(births).unwrap();
    assert_eq!(birth_route.len(), 4);
    assert_eq!(birth_delta.new_leaves, 4);
    check_all(&store, &gate, &rows, &mut m).unwrap();
    (
        m,
        json!({
            "scoped_cases": specs.len(),
            "equal_suffix_groups": suffix_counts.values().filter(|&&n| n > 1).count(),
            "full_width_zero_and_max": true,
            "head_minimum_change": true,
            "repeated_births": {"leaves": birth_route.len(), "new_leaves": birth_delta.new_leaves, "births_after_initial": birth_route.len() - 1},
            "rows": rows.len(),
        }),
    )
}
