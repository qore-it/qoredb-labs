use super::*;
use crate::{FramePacking, TierReadMode, VersionId};
use sha2::{Digest, Sha256};
use std::fs;
mod planned;
mod proofs;

fn request(i: u64) -> CommitRequest {
    let mut request = row(i);
    let mut x = i % 2 + 100;
    let mut s: String = (0..2048)
        .map(|_| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
            (b'A' + ((x >> 32) % 26) as u8) as char
        })
        .collect();
    s.push_str(&format!(":edit-{i}"));
    request.mutations[0].entity = format!("key-{}", i % 2);
    request.mutations[0].operation = Operation::Put { payload: s };
    request
}

fn staged(store: &Store, rows: usize) -> Batch {
    Batch::prepare_mode(store, rows, 0, true, FramePacking::Temporal)
        .unwrap()
        .unwrap()
}

fn setup() -> (tempfile::TempDir, Store) {
    let (dir, mut db) = sample(0);
    for n in 1..=8 {
        db.commit(&request(n)).unwrap();
    }
    (dir, db)
}

fn value(db: &Store, n: u64) -> Result<String> {
    let version = db
        .point(
            db.pin(None)?,
            &format!("key-{}", n % 2),
            Selector::Exact(VersionId {
                transaction: n,
                ordinal: 0,
            }),
        )?
        .unwrap();
    Ok(version.operation.payload().unwrap().to_owned())
}

#[test]
fn concurrent_tail_and_old_pins_cross_the_marker_once() {
    let (dir, mut db) = setup();
    let pin = db.pin(None).unwrap();
    let before = db.feed(pin, 0, PageLimits::default()).unwrap();
    let old = db.db.begin_read().unwrap();
    let pinned = Frames::open(&old, None).unwrap();
    let stable = Batch::prepare_with(&db, 4, 0, true).unwrap().unwrap();
    let pass = staged(&db, 4);
    assert_eq!(pass.packing.input_bytes, stable.moved_bytes());
    assert_eq!((pass.packing.independent, pass.packing.temporal), (2, 2));
    let reduction = pass.input_bytes - pass.moved_bytes();
    db.commit(&request(9)).unwrap();
    let mut info = db.info().unwrap();
    info.stored_frame_bytes -= reduction;
    pass.install(&mut db).unwrap();
    assert!(matches!(stable.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.info().unwrap(), info);
    assert!(!frame::is_packed(pinned.sparse(3).unwrap().value()));
    drop((pinned, old));
    let read = db.db.begin_read().unwrap();
    let tx = read.open_table(PACKS).unwrap().get(4).unwrap().unwrap();
    let routes = marker(&read.open_table(METADATA).unwrap())
        .unwrap()
        .unwrap();
    let directory = routes.directory(4, tx.value()).unwrap();
    for i in 1..=4 {
        let raw = &tx.value()[directory.span(i).unwrap()];
        assert_eq!(raw[4], if i <= 2 { 3 } else { 4 });
        if i > 2 {
            let base = &tx.value()[directory.span(i - 2).unwrap()];
            assert_eq!(raw[9..17], (i - 2).to_be_bytes());
            assert_eq!(&raw[17..49], Sha256::digest(base).as_slice());
        }
    }
    drop((read, tx));
    batch(&db, 4).install(&mut db).unwrap();
    assert!(db.packed_layout().unwrap() && db.compact_layout().unwrap());
    drop(db);
    let mut db = Store::open(dir.path().join("db"), Default::default()).unwrap();
    let after = db.feed(pin, 0, Default::default()).unwrap();
    assert_eq!(
        frame::canonical(&after).unwrap(),
        frame::canonical(&before).unwrap()
    );
    for n in 1..=9 {
        assert_eq!(db.commit(&request(n)).unwrap().sequence, n);
    }
}

#[test]
fn no_dictionary_crosses_a_seal_or_an_erasure_transition() {
    let (_dir, mut db) = setup();
    for _ in 0..2 {
        let range = staged(&db, 2);
        assert_eq!((range.packing.independent, range.packing.temporal), (2, 0));
        range.install(&mut db).unwrap();
    }
    let mut delete = request(9);
    delete.mutations[0].operation = Operation::Delete {
        reason: "withdrawn".into(),
    };
    db.commit(&delete).unwrap();
    let pin = db.pin(None).unwrap();
    let earlier = db.deleted_content(pin, "key-1").unwrap().unwrap();
    let mut restore = request(11);
    restore.mutations[0].operation = Operation::Restore {
        payload: request(11).mutations[0].operation.payload().unwrap().into(),
    };
    db.commit(&restore).unwrap();
    db.commit(&request(13)).unwrap();
    let range = staged(&db, 7);
    assert_eq!(range.packing.temporal, 2);
    range.install(&mut db).unwrap();
    assert_eq!(db.deleted_content(pin, "key-1").unwrap().unwrap(), earlier);
    assert_eq!(db.commit(&restore).unwrap().sequence, 10);
    assert_eq!(db.commit(&request(13)).unwrap().sequence, 11);
}

#[test]
fn verified_sparse_lookups_charge_the_extra_frame_and_reject_damaged_bases() {
    for mode in [TierReadMode::Frame, TierReadMode::Auto, TierReadMode::Whole] {
        let (dir, mut db) = setup();
        staged(&db, 8).install(&mut db).unwrap();
        drop(db);
        let tier = dir.path().join("tier");
        fs::create_dir(&tier).unwrap();
        let mut db = Store::open_bound(dir.path().join("db"), Default::default(), Some(&tier))
            .unwrap()
            .with_tier_reads(mode)
            .unwrap();
        Transfer::prepare(&db)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
        let file = fs::read_dir(tier).unwrap().next().unwrap().unwrap().path();
        let mut raw = fs::read(&file).unwrap();
        let end = |i: usize| {
            let at = raw.len() - 80 - 32 + 4 * (i - 1);
            u32::from_be_bytes(raw[at..at + 4].try_into().unwrap()) as u64
        };
        let expected = end(1) + end(3) - end(2);
        let read = || db.tier.as_ref().unwrap().reads();
        let first = value(&db, 3).unwrap();
        let prior = read();
        assert_eq!(value(&db, 3).unwrap(), first);
        let charged = read().since(prior);
        if mode == TierReadMode::Whole {
            assert_eq!(
                (
                    charged.whole_reads,
                    charged.whole_bytes,
                    charged.frame_reads
                ),
                (1, raw.len() as u64, 0)
            );
        } else {
            assert_eq!(
                (
                    charged.frame_reads,
                    charged.frame_bytes,
                    charged.whole_reads
                ),
                (2, expected, 0)
            );
        }
        raw[19] ^= 1;
        fs::write(file, raw).unwrap();
        if mode != TierReadMode::Whole {
            assert!(value(&db, 4).is_ok());
        }
        assert!(matches!(value(&db, 3), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn a_rechecksummed_pointer_cannot_reach_a_different_range() {
    let (_dir, mut db) = setup();
    for _ in 0..2 {
        staged(&db, 4).install(&mut db).unwrap();
    }
    let write = db.begin_write().unwrap();
    {
        let meta = write.open_table(METADATA).unwrap();
        let routes = marker(&meta).unwrap().unwrap();
        let mut packs = write.open_table(PACKS).unwrap();
        let first = packs.get(4).unwrap().unwrap().value().to_vec();
        let earlier = routes.directory(4, &first).unwrap().span(1).unwrap();
        let mut last = packs.get(8).unwrap().unwrap().value().to_vec();
        let child = routes.directory(8, &last).unwrap().span(7).unwrap();
        let raw = &mut last[child];
        assert_eq!(raw[4], 4);
        raw[9..17].copy_from_slice(&1u64.to_be_bytes());
        raw[17..49].copy_from_slice(&Sha256::digest(&first[earlier]));
        let (addressed, hash) = raw.split_at_mut(raw.len() - 32);
        hash.copy_from_slice(&Sha256::digest(addressed));
        packs.insert(8, last.as_slice()).unwrap();
    }
    write.commit().unwrap();
    let read = db.db.begin_read().unwrap();
    let frames = Frames::open(&read, None).unwrap();
    assert!(frames.get(1).is_ok());
    assert!(frames.sparse(8).is_ok());
    assert!(matches!(
        frames.sparse(7),
        Err(Error::Corrupt("gap between partitions"))
    ));
    assert!(matches!(
        db.audit_page(db.pin(None).unwrap(), 0, Default::default()),
        Err(Error::Corrupt(_))
    ));
}

#[test]
fn a_valid_legacy_wrapper_never_authorizes_a_new_codec() {
    let (dir, mut db) = setup();
    staged(&db, 4).install(&mut db).unwrap();
    let write = db.begin_write().unwrap();
    {
        let mut meta = write.open_table(METADATA).unwrap();
        assert!(
            meta.get(LAYOUT_KEY)
                .unwrap()
                .unwrap()
                .value()
                .starts_with(b"QPZ1")
        );
        let mut routes = marker(&meta).unwrap().unwrap();
        routes.packed = false;
        meta.insert(LAYOUT_KEY, routes.encode().as_slice()).unwrap();
    }
    write.commit().unwrap();
    drop(db);
    assert!(matches!(
        Store::open(dir.path().join("db"), Default::default()),
        Err(Error::Corrupt("packed frame outside a marked range"))
    ));
}

#[test]
fn crash_publishes_the_entire_dependency_set_or_none() {
    if let Some(path) = std::env::var_os("QDB_PACK_ABORT") {
        let mut db = Store::open(path, Default::default()).unwrap();
        ABORT.set(Some(std::env::var("QDB_PACK_SIDE").unwrap() == "new"));
        staged(&db, 4).install(&mut db).unwrap();
        panic!("missed packing crash");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("db");
            let mut db = Store::create_with_recovery(&path, Default::default(), mode).unwrap();
            for n in 1..=5 {
                db.commit(&request(n)).unwrap();
            }
            let batch = staged(&db, 4);
            let mut info = db.info().unwrap();
            let expected = value(&db, 3).unwrap();
            if after {
                info.stored_frame_bytes -= batch.input_bytes - batch.moved_bytes();
            }
            drop(db);
            let out = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "partition::tests::packing::crash_publishes_the_entire_dependency_set_or_none",
                ])
                .env("QDB_PACK_ABORT", &path)
                .env("QDB_PACK_SIDE", if after { "new" } else { "old" })
                .output()
                .unwrap();
            assert_eq!(out.status.signal(), Some(6), "{out:?}");
            let mut db = Store::open(path, Default::default()).unwrap();
            assert_eq!(db.info().unwrap(), info);
            assert_eq!(db.packed_layout().unwrap(), after);
            assert_eq!(value(&db, 3).unwrap(), expected);
            assert_eq!(db.commit(&request(3)).unwrap().sequence, 3);
            assert_eq!(db.commit(&request(6)).unwrap().sequence, 6);
        }
    }
}
