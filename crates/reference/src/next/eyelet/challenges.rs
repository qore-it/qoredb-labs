use super::{CAP, Mode, ORDER_BYTES, Route, create, encode, order};
use crate::next::{
    Encoding, Engine, Error, INDEX_BANK_BYTES, INDEX_PAIRS_PER_EXTENT, Layout, Pin, Placement,
    Submission, Work, catalog::Session, crash, packs::Address, tree::tuck::Capture,
};
use qoredb::{Mutation, Operation, TransactionRequest};
use std::{fs, os::unix::fs::FileExt, path::Path};

fn put(id: &str, key: u64) -> TransactionRequest {
    TransactionRequest {
        request_id: id.into(),
        conditions: vec![],
        mutations: vec![Mutation {
            entity: format!("key/{key}"),
            event_time: Some(-1),
            operation: Operation::Put {
                payload: "v".repeat(key as usize + 1),
            },
        }],
    }
}

fn seeded(path: &Path, mode: Mode, n: u64) -> (Engine, Pin) {
    let mut db = create(path, mode).unwrap();
    let base = db.pin("main", None).unwrap();
    for i in 1..=n {
        db.transact(&base, &put(&format!("seed/{i}"), i)).unwrap();
    }
    let tip = db.pin("main", None).unwrap();
    (db, tip)
}

fn address(db: &mut Engine, position: u64) -> Address {
    db.run(|s| s.address(position)).unwrap()
}

fn raw(w: Work) -> u64 {
    w.index_read_bytes
        + w.control_read_bytes
        + w.pack_read_bytes
        + w.index_write_bytes
        + w.control_write_bytes
        + w.pack_write_bytes
        + w.readback_bytes
}

fn flip(layout: &Layout, bank: u64) {
    let width = 2 * INDEX_PAIRS_PER_EXTENT;
    let path = layout
        .home
        .join("index")
        .join(format!("extent-{:016x}.bin", bank / width));
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let offset = bank % width * INDEX_BANK_BYTES + 16;
    let mut byte = [0];
    f.read_exact_at(&mut byte, offset).unwrap();
    byte[0] ^= 1;
    f.write_all_at(&byte, offset).unwrap();
    f.sync_all().unwrap();
}

#[test]
fn moved_prefix_rolls_over_and_never_reactivates() {
    let tmp = tempfile::tempdir().unwrap();
    for mode in [Mode::Original, Mode::Compact, Mode::Wide, Mode::Direct] {
        let root = tmp.path().join(format!("{mode:?}"));
        let (mut db, pin) = seeded(&root, mode, 16);
        let before = db.work();
        for (i, pos) in [4, 6, 8, 10, 12, 14, 4, 12, 12].into_iter().enumerate() {
            let (lane, code) = if i == 7 {
                (Placement::Hot, Encoding::Json)
            } else {
                (Placement::Online, Encoding::Framed)
            };
            db.relocate(pos, lane, code).unwrap();
            if matches!(mode, Mode::Wide | Mode::Direct) {
                let route = db.head.eyelet.as_ref().unwrap();
                assert!(route.moved.len() <= CAP);
                assert!(route.excepted(pos));
            }
        }
        let after = db.work();
        assert_eq!(after.retired_files - before.retired_files, 18);
        assert_eq!(after.switches - before.switches, 9);
        drop(db);
        let mut db = Engine::open(&root).unwrap();
        if matches!(mode, Mode::Wide | Mode::Direct) {
            let r = db.head.eyelet.as_ref().unwrap();
            assert_eq!((r.through, r.moved.as_slice()), (6, &[8, 10, 12, 14][..]));
        }
        let start = db.work();
        db.disk.capture = Some(Capture::default());
        for pos in 1..=16 {
            let v = db.get(&pin, &format!("key/{pos}")).unwrap().unwrap();
            assert_eq!(v.id.transaction, pos);
        }
        let end = db.work();
        let trace = db.disk.capture.take().unwrap();
        assert_eq!(trace.packs.len(), 16);
        if mode == Mode::Direct {
            assert_eq!(trace.eyelet.direct, [7, 9, 11, 13, 15, 16]);
            assert_eq!(trace.eyelet.diverted, 10);
        } else {
            assert!(trace.eyelet.direct.is_empty());
            assert_eq!(trace.eyelet.positions.len(), 16);
        }
        println!(
            "Eyelet moves {mode:?}: {}",
            serde_json::json!({
                "traffic":raw(after)-raw(before),
                "control_write":after.control_write_bytes-before.control_write_bytes,
                "index_write":after.index_write_bytes-before.index_write_bytes,
                "retired_bytes":after.retired_bytes-before.retired_bytes,
                "open":raw(start),"lookup":raw(end)-raw(start),
                "order_calls":trace.eyelet.positions.len()
            })
        );
        for pos in 1..=16 {
            db.verify_pack(pos).unwrap();
        }
    }
}

#[test]
fn abandoning_a_move_does_not_choose_it_or_poison_the_next_attempt() {
    for (stop, selected) in [
        ("partial", false),
        ("staged", false),
        ("selected", true),
        ("retiring", true),
        ("before-ack", true),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("restart");
        let (mut db, pin) = seeded(&root, Mode::Direct, 4);
        let old = address(&mut db, 1);
        let expected = db.decision(1).unwrap();
        drop(db);
        crash::interrupt_as(&root, stop, "move");
        let mut db = Engine::open(&root).unwrap();
        let current = address(&mut db, 1);
        assert_eq!(current.info.placement == Placement::Online, selected);
        assert_eq!(db.head.eyelet.as_ref().unwrap().excepted(1), selected);
        assert_eq!(old.primary.path(&db.disk.layout).exists(), !selected);
        assert_eq!(old.replica.path(&db.disk.layout).exists(), !selected);
        assert_eq!(
            db.get(&pin, "key/1").unwrap().as_ref(),
            Some(&expected.events[0])
        );
        assert_eq!(db.decision(1).unwrap(), expected);
        assert!(!root.join("PENDING").exists());
        // In the abandoned case reuse the revision for a different pack.
        db.relocate(2, Placement::Online, Encoding::Framed).unwrap();
        assert_eq!(address(&mut db, 1), current);
        db.verify_pack(1).unwrap();
        db.verify_pack(2).unwrap();
    }
}

#[test]
fn interruption_cannot_split_a_relocation_from_its_cutoff() {
    for (stop, selected) in [("staged", false), ("selected", true)] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("cut");
        let (mut db, tip) = seeded(&root, Mode::Direct, 12);
        for first in [3, 5, 7, 9] {
            db.relocate(first, Placement::Online, Encoding::Framed)
                .unwrap();
        }
        let birth = address(&mut db, 12);
        let attempted = db.info().unwrap().revision + 1;
        drop(db);
        crash::interrupt_as(&root, stop, "move-last");
        let mut db = Engine::open(&root).unwrap();
        let route = db.head.eyelet.as_ref().unwrap();
        assert_eq!(route.through, if selected { 3 } else { 0 });
        assert!(route.excepted(3));
        assert_eq!(route.excepted(12), selected);
        assert_eq!(route.excepted(1), selected);
        assert_eq!(route.moved.len(), CAP);
        db.disk.capture = Some(Capture::default());
        for i in [1, 3, 12] {
            let v = db.get(&tip, &format!("key/{i}")).unwrap().unwrap();
            assert_eq!(v.id.transaction, i);
        }
        let trace = db.disk.capture.take().unwrap();
        if selected {
            assert_eq!(trace.eyelet.positions, [1, 3, 12]);
        } else {
            assert_eq!(trace.eyelet.positions, [3]);
            assert_eq!(trace.eyelet.direct, [1, 12]);
        }
        // move-last keeps Hot/Json; the selected revision distinguishes copies.
        let current = address(&mut db, 12);
        assert_eq!(db.verify_pack(12).unwrap(), birth.info);
        assert_eq!(current == birth, !selected);
        assert_eq!(current.primary.revision == attempted, selected);
        assert_eq!(birth.primary.path(&db.disk.layout).exists(), !selected);
        assert_eq!(birth.replica.path(&db.disk.layout).exists(), !selected);
    }
}

#[test]
fn resurrected_original_cannot_rescue_a_lost_replacement() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("stale");
    let (mut db, pin) = seeded(&root, Mode::Direct, 4);
    let old = address(&mut db, 1);
    let bytes = fs::read(old.primary.path(&db.disk.layout)).unwrap();
    db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
    let current = address(&mut db, 1);
    for p in [old.primary, old.replica] {
        let path = p.path(&db.disk.layout);
        assert!(!path.exists());
        fs::write(path, &bytes).unwrap();
    }
    fs::remove_file(current.primary.path(&db.disk.layout)).unwrap();
    let req = put("next", 1);
    assert!(db.preview(&pin, &req).is_ok());
    assert_eq!(db.work().fallback_reads, 1);
    fs::remove_file(current.replica.path(&db.disk.layout)).unwrap();
    let before = db.info().unwrap();
    assert!(matches!(db.preview(&pin, &req), Err(Error::Corrupt(_))));
    assert_eq!(db.info().unwrap(), before);
    assert!(matches!(db.get(&pin, "key/1"), Err(Error::Corrupt(_))));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}

#[test]
fn a_direct_pin_checks_the_neighbour_and_both_lanes_on_every_read() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = create(&tmp.path().join("neighbour"), Mode::Direct).unwrap();
    let base = db.pin("main", None).unwrap();
    let group = [1, 2, 3].map(|i| Submission {
        base: base.clone(),
        request: put(&format!("one/{i}"), i),
    });
    let rows = db.transact_batch(&group).unwrap();
    let tip = db.pin("main", None).unwrap();
    let old = address(&mut db, 1);
    let mut s = Session::new(&mut db.disk, &db.head);
    assert_eq!(
        s.at(std::slice::from_ref(&tip), "key/1").unwrap().as_ref(),
        Some(&rows[0].events[0])
    );
    // Change one byte of the last member, leaving the first member intact.
    for (n, p) in [old.primary, old.replica].iter().enumerate() {
        let path = p.path(&s.disk.layout);
        let raw = fs::read(&path).unwrap();
        let at = raw.windows(4).rposition(|w| w == b"vvvv").unwrap();
        let f = fs::OpenOptions::new().write(true).open(path).unwrap();
        f.write_all_at(b"w", at as u64).unwrap();
        f.sync_all().unwrap();
        let read = s.at(std::slice::from_ref(&tip), "key/1");
        if n == 0 {
            assert_eq!(read.unwrap().as_ref(), Some(&rows[0].events[0]));
            assert_eq!(s.disk.work.fallback_reads, 1);
        } else {
            assert!(matches!(read, Err(Error::Corrupt(_))));
        }
    }
    assert!(!s.dirty());
}

#[test]
fn a_skipped_damaged_order_leaf_changes_refusal() {
    let tmp = tempfile::tempdir().unwrap();
    for mode in [Mode::Compact, Mode::Wide, Mode::Direct] {
        let (mut db, base) = seeded(&tmp.path().join(format!("{mode:?}")), mode, 40);
        db.disk.capture = Some(Capture::default());
        let first = db.decision(1).unwrap();
        let trace = db.disk.capture.take().unwrap();
        assert!(trace.reads.len() > 1);
        let req = put("next", 1);
        let expected = db.preview(&base, &req).unwrap();
        flip(&db.disk.layout, trace.reads.last().unwrap().id);
        let before = db.info().unwrap();
        let result = db.preview(&base, &req);
        if mode == Mode::Direct {
            assert_eq!(result.unwrap(), expected);
            assert_eq!(
                db.get(&base, "key/1").unwrap().as_ref(),
                Some(&first.events[0])
            );
        } else {
            assert!(matches!(result, Err(Error::Corrupt(_))));
        }
        assert_eq!(db.info().unwrap(), before);
        assert!(matches!(db.decision(1), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn selected_state_damage_is_not_absence() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut db, pin) = seeded(&tmp.path().join("state"), Mode::Direct, 3);
    db.disk.capture = Some(Capture::default());
    db.get(&pin, "key/1").unwrap().unwrap();
    let trace = db.disk.capture.take().unwrap();
    assert_eq!(trace.eyelet.direct, [1]);
    flip(&db.disk.layout, trace.reads[0].id);
    assert!(matches!(db.get(&pin, "key/1"), Err(Error::Corrupt(_))));
}

#[test]
fn repair_from_only_the_replica_pays_for_new_copies_and_diverts_reads() {
    let tmp = tempfile::tempdir().unwrap();
    for mode in [Mode::Compact, Mode::Direct] {
        let path = tmp.path().join(format!("repair-{mode:?}"));
        let (mut db, pin) = seeded(&path, mode, 20);
        let expected = db.get(&pin, "key/2").unwrap();
        let lost = address(&mut db, 2);
        fs::remove_file(lost.primary.path(&db.disk.layout)).unwrap();
        let before = db.work();
        let new = db.relocate(2, Placement::Hot, Encoding::Json).unwrap();
        let after = db.work();
        assert_eq!(after.fallback_reads - before.fallback_reads, 1);
        assert_eq!(after.pack_reads - before.pack_reads, 2);
        assert_eq!(
            after.pack_read_bytes - before.pack_read_bytes,
            lost.info.bytes_per_copy
        );
        assert_eq!(
            after.pack_write_bytes - before.pack_write_bytes,
            2 * new.bytes_per_copy
        );
        assert_eq!(
            after.retired_bytes - before.retired_bytes,
            lost.info.bytes_per_copy
        );
        assert_eq!(after.pack_syncs - before.pack_syncs, 2);
        assert_eq!(after.switches - before.switches, 1);
        assert!(!lost.replica.path(&db.disk.layout).exists());
        assert_ne!(address(&mut db, 2).primary.revision, lost.primary.revision);
        drop(db);
        let mut db = Engine::open(&path).unwrap();
        db.disk.capture = Some(Capture::default());
        assert_eq!(db.get(&pin, "key/2").unwrap(), expected);
        let trace = db.disk.capture.take().unwrap();
        assert_eq!(trace.eyelet.positions, [2]);
        assert!(trace.eyelet.direct.is_empty());
        assert_eq!(new, db.verify_pack(2).unwrap());
        println!(
            "Eyelet repair {mode:?}: {}",
            serde_json::json!({
                "traffic":raw(after)-raw(before),"verified_read":lost.info.bytes_per_copy,
                "pack_write":after.pack_write_bytes-before.pack_write_bytes,
                "retired":after.retired_bytes-before.retired_bytes
            })
        );
    }
}

#[test]
fn canonical_pins_and_checked_boundaries() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut db, _) = seeded(&tmp.path().join("limits"), Mode::Direct, 3);
    let a = address(&mut db, 1);
    let raw = encode(&a).unwrap();
    assert_eq!(raw.len(), ORDER_BYTES);
    for n in 0..raw.len() {
        assert!(order(1, &raw[..n]).is_err());
    }
    assert!(order(u64::MAX, &raw).is_ok());
    assert!(order(0, &raw).is_err());
    let mut wide = raw.clone();
    wide[0] |= 7;
    assert!(order(u64::MAX, &wide).is_err());
    assert!(order(u64::MAX - 7, &wide).is_ok());
    let mut altered = a.clone();
    altered.replica.id = 0;
    assert!(encode(&altered).is_err());
    let mut pin = vec![0u8; 10];
    pin[0] = 1;
    pin.extend(raw);
    let r = db.head.eyelet.as_ref().unwrap();
    assert_eq!(r.decode_event(&pin).unwrap().1.unwrap(), a);
    pin[10] |= 1 << 5;
    assert!(r.decode_event(&pin).is_err());
    let mut invalid = Route {
        mode: Mode::Direct,
        through: 0,
        moved: vec![1, 1],
    };
    assert!(invalid.validate(&db.head).is_err());
    invalid.moved = (1..=CAP as u64 + 1).collect();
    assert!(invalid.validate(&db.head).is_err());
    db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
    let later = encode(&address(&mut db, 1)).unwrap();
    assert_eq!(later.len(), 77);
    assert!(order(1, &later[..45]).is_err());
}
