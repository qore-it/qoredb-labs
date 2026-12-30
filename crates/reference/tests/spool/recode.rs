//! 48-to-64-bit owner recode, offline neighbors and interrupted switches.
use super::codec::Capsule;
use super::format::Prefix;
use super::gate::{Meter, Recovery};
use super::lookup::lookup_name;
use super::route::{Interrupt, build_recode, publish_proposal, submit};
use super::store::Store;
use super::support::{capsule, check_all, name_for, suffix_value};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

fn add_rows(
    store: &Store,
    gate: &super::gate::Gate,
    writer: &mut super::gate::Writer,
    prefix: Prefix,
    values: &[u64],
    tag: &mut u64,
    m: &mut Meter,
) -> Vec<Capsule> {
    let mut rows = Vec::new();
    for value in values {
        let row = capsule(
            prefix.scope,
            name_for(prefix.high, suffix_value(*value)),
            *tag,
        );
        let res = submit(store, gate, writer, &row, Interrupt::None, m).unwrap();
        assert_eq!(res.ordinal, *tag);
        rows.push(row);
        *tag += 1;
    }
    rows
}

pub fn run(root: &Path) -> (Meter, Value) {
    let dir = root.join("recode");
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let a = Prefix {
        scope: 1,
        high: 0x1111_1111,
    };
    let b = Prefix {
        scope: 2,
        high: 0x2222_2222,
    };
    let c = Prefix {
        scope: 1,
        high: 0x3333_3333,
    };
    let d = Prefix {
        scope: 2,
        high: 0x4444_4444,
    };
    let mut rows = Vec::new();
    let mut tag = 1u64;
    rows.extend(add_rows(
        &store,
        &gate,
        &mut writer,
        a,
        &[10, 20, 30, 40, 50, 60, 70, 80, 90, 100],
        &mut tag,
        &mut m,
    ));
    rows.extend(add_rows(
        &store,
        &gate,
        &mut writer,
        b,
        &[11, 22, 33],
        &mut tag,
        &mut m,
    ));
    rows.extend(add_rows(
        &store,
        &gate,
        &mut writer,
        c,
        &[12, 23, 34, 45],
        &mut tag,
        &mut m,
    ));
    rows.extend(add_rows(
        &store,
        &gate,
        &mut writer,
        d,
        &[13, 24, 35, 46, 57, 68],
        &mut tag,
        &mut m,
    ));
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    let tape0 = fs::read(dir.join("tape.bin")).unwrap();
    let seal0 = fs::read(dir.join("tape.seal")).unwrap();
    let old_reader = store.open_reader(&gate, &mut m).unwrap();
    let before = m.clone();
    let proposal = build_recode(&store, &gate, a, &mut m).unwrap();
    assert_eq!(proposal.owner.width, 1);
    let recoded = publish_proposal(
        &store,
        &gate,
        &mut writer,
        &proposal,
        None,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(recoded.kind, super::route::Kind::Recode);
    let available_delta = m.diff(&before);
    assert_eq!(
        (
            available_delta.tape_write_bytes,
            available_delta.tape_readback_bytes
        ),
        (0, 0)
    );
    assert_eq!(fs::read(dir.join("tape.bin")).unwrap(), tape0);
    assert_eq!(fs::read(dir.join("tape.seal")).unwrap(), seal0);
    let pin_a = gate.owner(a).unwrap();
    let owner_a = store.load_owner_full(&pin_a, &mut oracle, false).unwrap();
    assert_eq!(owner_a.width, 1);
    let pin_b = gate.owner(b).unwrap();
    let owner_b = store.load_owner_full(&pin_b, &mut oracle, false).unwrap();
    assert_eq!(owner_b.width, 0);
    let reader = store.open_reader(&gate, &mut m).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &old_reader, a.scope, &rows[0].name, &mut m).unwrap_err(),
        "stale-selector"
    );
    let wide_negative = name_for(a.high, suffix_value(999));
    let before = oracle.clone();
    assert!(
        lookup_name(&store, &gate, &reader, a.scope, &wide_negative, &mut oracle)
            .unwrap()
            .is_none()
    );
    let wide_miss = oracle.diff(&before);
    assert_eq!(
        (
            wide_miss.position_line_bytes,
            wide_miss.tape_read_bytes,
            wide_miss.name_line_bytes
        ),
        (0, 0, 96)
    );
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    // Offline narrow neighbor while another owner expands.
    let path_b = store.owner_path(&pin_b);
    let backup_b = path_b.with_extension("off");
    fs::rename(&path_b, &backup_b).unwrap();
    let first_b = rows
        .iter()
        .find(|r| Prefix::of(r.scope, &r.name) == b)
        .unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, first_b.scope, &first_b.name, &mut m).unwrap_err(),
        "miss-owner"
    );
    let before = m.clone();
    let proposal_c = build_recode(&store, &gate, c, &mut m).unwrap();
    let recoded_c = publish_proposal(
        &store,
        &gate,
        &mut writer,
        &proposal_c,
        None,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(recoded_c.ordinal, gate.through());
    let offline_delta = m.diff(&before);
    assert_eq!(
        (
            offline_delta.tape_write_bytes,
            offline_delta.tape_readback_bytes
        ),
        (0, 0)
    );
    fs::rename(&backup_b, &path_b).unwrap();
    let owner_b_restored = store.load_owner_full(&pin_b, &mut oracle, false).unwrap();
    assert_eq!(owner_b_restored.width, 0);
    let owner_c = store
        .load_owner_full(&gate.owner(c).unwrap(), &mut oracle, false)
        .unwrap();
    assert_eq!(owner_c.width, 1);
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    // Interrupt before selection.
    let old_pin_d = gate.owner(d).unwrap();
    let old_reader = store.open_reader(&gate, &mut m).unwrap();
    let proposal_d = build_recode(&store, &gate, d, &mut m).unwrap();
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &proposal_d,
            None,
            Interrupt::BeforeSwitch,
            &mut m
        )
        .unwrap_err(),
        "interrupted-before-switch"
    );
    assert!(gate.dirty() && gate.staged().is_some() && !gate.staged().unwrap().committed);
    assert_eq!(
        lookup_name(
            &store,
            &gate,
            &old_reader,
            d.scope,
            &rows.last().unwrap().name,
            &mut m
        )
        .unwrap_err(),
        "dirty"
    );
    let before = m.clone();
    let (store2, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, Recovery::RolledBack);
    let rollback_delta = m.diff(&before);
    assert!(!gate.dirty() && gate.staged().is_none());
    assert_eq!(gate.owner(d).unwrap(), old_pin_d);
    let owner_d_narrow = store2
        .load_owner_full(&old_pin_d, &mut oracle, false)
        .unwrap();
    assert_eq!(owner_d_narrow.width, 0);
    let probe_reader = store2.open_reader(&gate, &mut m).unwrap();
    assert!(
        lookup_name(
            &store2,
            &gate,
            &probe_reader,
            d.scope,
            &rows.last().unwrap().name,
            &mut m
        )
        .unwrap()
        .is_some()
    );
    // Interrupt after selection.
    let mut writer2 = store2.open_writer(&gate, &mut m).unwrap();
    let old_reader2 = store2.open_reader(&gate, &mut m).unwrap();
    let proposal_d2 = build_recode(&store2, &gate, d, &mut m).unwrap();
    assert_eq!(
        publish_proposal(
            &store2,
            &gate,
            &mut writer2,
            &proposal_d2,
            None,
            Interrupt::AfterSwitch,
            &mut m
        )
        .unwrap_err(),
        "interrupted-after-switch"
    );
    assert!(gate.dirty() && gate.staged().unwrap().committed);
    let staged = gate.retained();
    assert_eq!(staged.staged_bytes, 180);
    let seals = dir.join("tape.seal");
    fs::write(&seals, &seal0[..seal0.len() - 32]).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).err(), Some("tape cut"));
    assert!(gate.dirty() && store2.owner_path(&old_pin_d).exists());
    fs::write(&seals, &seal0).unwrap();
    let mut damaged = seal0.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&seals, &damaged).unwrap();
    assert_eq!(Store::open(&dir, &gate, &mut m).err(), Some("tape-seal"));
    assert!(gate.dirty() && store2.owner_path(&old_pin_d).exists());
    fs::write(&seals, &seal0).unwrap();
    let before = m.clone();
    let (store3, recovery) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(recovery, Recovery::ValidatedAfter);
    let after_commit_delta = m.diff(&before);
    assert!(!gate.dirty() && gate.staged().is_none());
    let owner_d_wide = store3
        .load_owner_full(&gate.owner(d).unwrap(), &mut oracle, false)
        .unwrap();
    assert_eq!(owner_d_wide.width, 1);
    assert_eq!(
        lookup_name(
            &store3,
            &gate,
            &old_reader2,
            d.scope,
            &rows.last().unwrap().name,
            &mut m
        )
        .unwrap_err(),
        "stale-selector"
    );
    assert!(!store3.owner_path(&old_pin_d).exists());
    check_all(&store3, &gate, &rows, &mut oracle).unwrap();
    assert_eq!(fs::read(dir.join("tape.bin")).unwrap(), tape0);
    assert_eq!(fs::read(dir.join("tape.seal")).unwrap(), seal0);
    let mut resumed = store3.open_writer(&gate, &mut m).unwrap();
    let before = m.clone();
    for (prefix, width) in [(a, 1), (b, 0)] {
        rows.extend(add_rows(
            &store3,
            &gate,
            &mut resumed,
            prefix,
            &[9001, 9002, 9003],
            &mut tag,
            &mut m,
        ));
        let latest = store3
            .load_owner_full(&gate.owner(prefix).unwrap(), &mut oracle, false)
            .unwrap();
        assert_eq!(latest.width, width);
    }
    let growth = m.diff(&before);
    assert_eq!(growth.tape_writes, 6);
    assert!(fs::read(dir.join("tape.bin")).unwrap().starts_with(&tape0));
    assert!(fs::read(dir.join("tape.seal")).unwrap().starts_with(&seal0));
    let (reopened, mode) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(mode, Recovery::Clean);
    check_all(&reopened, &gate, &rows, &mut oracle).unwrap();
    (
        m.clone(),
        json!({
            "available_prefix": {
                "recode_delta": available_delta,
                "other_width": 0,
                "tape_unchanged": true,
                "old_reader_stale": true,
                "wide_negative_miss": wide_miss,
            },
            "offline_prefix": {
                "recode_delta": offline_delta,
                "offline_lookup": "miss-owner",
                "offline_owner_restored_width": 0,
                "offline_recode_succeeded": true,
            },
            "interrupt_before": {
                "recovery": "RolledBack",
                "delta": rollback_delta,
                "width": 0,
                "old_pin_preserved": true,
            },
            "interrupt_after": {
                "staged":staged,"missing_seal_refused":true,"bad_seal_refused":true,
                "recovery": "ValidatedAfter",
                "delta": after_commit_delta,
                "width": 1,
                "old_pin_refused": true,
                "old_file_retired": true,
            },
            "tape_unchanged": true,
            "tape_bytes": tape0.len(),
            "tape_seal_bytes": seal0.len(),
            "mixed_width_growth":growth,
            "verified_after_growth":rows.len(),
            "work": m.clone(),
            "oracle": oracle,
        }),
    )
}
