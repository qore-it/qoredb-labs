use super::*;
use crate::{TierReadMode, VersionId};

fn convert(db: &Store, rows: usize) -> Batch {
    Batch::prepare_with(db, rows, 0, true).unwrap().unwrap()
}

fn assert_page(db: &Store, before: &crate::Page<crate::Transaction, u64>) {
    let after = db.feed(before.cut, 0, PageLimits::default()).unwrap();
    assert_eq!(
        frame::canonical(&after).unwrap(),
        frame::canonical(before).unwrap()
    );
}

#[test]
fn switching_only_the_planned_prefix_preserves_concurrent_commits_and_old_pins() {
    let (dir, mut db) = sample(4);
    let before = db.db.begin_read().unwrap();
    let old = Frames::open(&before, None).unwrap();
    let pin = db.pin(None).unwrap();
    let page = db.feed(pin, 0, PageLimits::default()).unwrap();
    let change = convert(&db, 3);
    let stale = convert(&db, 2);
    assert_eq!(change.converted(), 3);
    let delta = change.input_bytes - change.moved_bytes();
    db.commit(&row(5)).unwrap();
    let mut expected = db.info().unwrap();
    expected.stored_frame_bytes -= delta;
    change.install(&mut db).unwrap();
    assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.info().unwrap(), expected);
    let after = db.db.begin_read().unwrap();
    let current = Frames::open(&after, None).unwrap();
    for seq in 1..=4 {
        let legacy = old.get(seq).unwrap();
        let stored = current.get(seq).unwrap();
        assert!(!frame::is_compact(legacy.value()));
        assert_eq!(frame::is_compact(stored.value()), seq <= 3);
        assert_eq!(
            frame::declared_size(legacy.value()).unwrap(),
            frame::declared_size(stored.value()).unwrap()
        );
    }
    drop((before, after, old, current));
    batch(&db, 2).install(&mut db).unwrap();
    assert_eq!(db.info().unwrap(), expected);
    assert!(db.compact_layout().unwrap());
    drop(db);
    let mut db = Store::open(dir.path().join("db"), Default::default()).unwrap();
    assert_page(&db, &page);
    assert_eq!(db.commit(&row(1)).unwrap().sequence, 1);
    assert_eq!(
        db.audit_page(db.pin(None).unwrap(), 0, Default::default())
            .unwrap()
            .transactions,
        5
    );
}

#[test]
fn compressed_and_compact_winners_can_share_a_verified_range() {
    let (dir, mut db) = sample(0);
    let mut long = row(1);
    long.mutations[0].operation = Operation::Put {
        payload: "repeat ".repeat(8192),
    };
    db.commit(&long).unwrap();
    let legacy = db.db.begin_read().unwrap();
    let original = legacy
        .open_table(FRAMES)
        .unwrap()
        .get(1)
        .unwrap()
        .unwrap()
        .value()
        .to_vec();
    drop(legacy);
    assert_eq!(original[4], 1);
    let first = convert(&db, 1);
    assert_eq!(first.converted(), 0);
    first.install(&mut db).unwrap();
    assert!(!db.compact_layout().unwrap());
    long.request_id = "next".into();
    db.commit(&long).unwrap();
    db.commit(&row(3)).unwrap();
    let before = db
        .feed(db.pin(None).unwrap(), 0, Default::default())
        .unwrap();
    let next = convert(&db, 2);
    assert_eq!((next.rows(), next.converted()), (2, 1));
    next.install(&mut db).unwrap();
    let read = db.db.begin_read().unwrap();
    let frames = Frames::open(&read, None).unwrap();
    assert_eq!(frames.get(1).unwrap().value(), original);
    assert_eq!(frames.get(2).unwrap().value()[4], 1);
    assert!(frame::is_compact(frames.get(3).unwrap().value()));
    drop((read, frames, db));
    let tier = dir.path().join("tier");
    std::fs::create_dir(&tier).unwrap();
    let mut db = Store::open_bound(dir.path().join("db"), Default::default(), Some(&tier)).unwrap();
    for _ in 0..2 {
        Transfer::prepare(&db)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    let mut db = db.with_tier_reads(TierReadMode::Frame).unwrap();
    for _ in 0..2 {
        Backfill::prepare(&db)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    assert_page(&db, &before);
    assert_eq!(db.commit(&long).unwrap().sequence, 2);
    assert!(db.compact_layout().unwrap());
}

#[test]
fn hot_or_unmarked_compact_bytes_cannot_be_read_or_moved() {
    let (_dir, mut db) = sample(2);
    convert(&db, 1).install(&mut db).unwrap();
    let read = db.db.begin_read().unwrap();
    let original = read.open_table(FRAMES).unwrap().get(2).unwrap().unwrap();
    let tx = frame::decode(original.value(), db.info().unwrap().store_id, 2).unwrap();
    let packed = frame::compact_candidate(&tx, original.value())
        .unwrap()
        .unwrap();
    let write = db.begin_write().unwrap();
    write
        .open_table(FRAMES)
        .unwrap()
        .insert(2, packed.as_slice())
        .unwrap();
    write.commit().unwrap();
    let read = db.db.begin_read().unwrap();
    let frames = Frames::open(&read, None).unwrap();
    assert!(matches!(
        frames.sparse(2),
        Err(Error::Corrupt("compact frame outside a marked range"))
    ));
    assert!(matches!(
        Batch::prepare(&db, 1, 0),
        Err(Error::Corrupt("compact frame outside a marked range"))
    ));

    let (dir, mut db) = sample(2);
    let tier = dir.path().join("objects");
    std::fs::create_dir(&tier).unwrap();
    convert(&db, 2).install(&mut db).unwrap();
    drop(db);
    let db = Store::open_bound(dir.path().join("db"), Default::default(), Some(&tier)).unwrap();
    let write = db.begin_write().unwrap();
    {
        let mut meta = write.open_table(METADATA).unwrap();
        let mut routes = marker(&meta).unwrap().unwrap();
        routes.compact = false;
        meta.insert(LAYOUT_KEY, routes.encode().as_slice()).unwrap();
    }
    write.commit().unwrap();
    let read = db.db.begin_read().unwrap();
    let frames = Frames::open(&read, Some(db.tier.as_ref().unwrap())).unwrap();
    assert!(matches!(
        frames.get(1),
        Err(Error::Corrupt("compact frame outside a marked range"))
    ));
    assert!(matches!(
        Transfer::prepare(&db),
        Err(Error::Corrupt("compact frame outside a marked range"))
    ));
    assert_eq!(std::fs::read_dir(tier).unwrap().count(), 0);
}

#[test]
fn corrupt_compact_marker_never_selects_a_legacy_reader() {
    let (dir, mut db) = sample(3);
    convert(&db, 3).install(&mut db).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut meta = tx.open_table(METADATA).unwrap();
        let mut raw = meta.get(LAYOUT_KEY).unwrap().unwrap().value().to_vec();
        assert!(raw.starts_with(b"QPC1"));
        raw[12] ^= 1;
        meta.insert(LAYOUT_KEY, raw.as_slice()).unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    assert!(matches!(
        Store::open(dir.path().join("db"), Default::default()),
        Err(Error::Corrupt("compact route checksum mismatch"))
    ));
}

#[test]
fn deleted_winners_and_earlier_live_versions_survive_sealing() {
    let (_dir, mut db) = sample(1);
    let mut deletion = row(2);
    deletion.mutations[0].operation = Operation::Delete {
        reason: "withdrawn".into(),
    };
    db.commit(&deletion).unwrap();
    let cut = db.pin(None).unwrap();
    let before = db.deleted_content(cut, "shared").unwrap().unwrap();
    let mut restore = row(3);
    restore.mutations[0].operation = Operation::Restore {
        payload: "restored".into(),
    };
    db.commit(&restore).unwrap();
    convert(&db, 3).install(&mut db).unwrap();
    assert_eq!(db.deleted_content(cut, "shared").unwrap().unwrap(), before);
    assert_eq!(
        before.0.prior_live,
        Some(VersionId {
            transaction: 1,
            ordinal: 0
        })
    );
    assert_eq!(
        db.point(db.pin(None).unwrap(), "shared", Selector::Latest)
            .unwrap()
            .unwrap()
            .operation
            .payload(),
        Some("restored")
    );
}

#[test]
fn compact_marker_and_revised_totals_publish_in_one_crash_boundary() {
    if let Some(path) = std::env::var_os("QDB_COMPACT_CRASH") {
        let mut db = Store::open(path, Default::default()).unwrap();
        ABORT.set(Some(std::env::var("QDB_COMPACT_AFTER").unwrap() == "true"));
        convert(&db, 2).install(&mut db).unwrap();
        panic!("missed compaction crash");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for after in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("db");
            let mut db = Store::create_with_recovery(&path, Default::default(), mode).unwrap();
            for i in 1..=3 {
                db.commit(&row(i)).unwrap();
            }
            let pin = db.pin(None).unwrap();
            let expected = db.feed(pin, 0, Default::default()).unwrap();
            let mut info = db.info().unwrap();
            let staged = convert(&db, 2);
            if after {
                info.stored_frame_bytes -= staged.input_bytes - staged.moved_bytes();
            }
            drop(db);
            let child=Command::new(std::env::current_exe().unwrap()).args(["--exact",
                "partition::tests::compact::compact_marker_and_revised_totals_publish_in_one_crash_boundary"])
                .env("QDB_COMPACT_CRASH",&path).env("QDB_COMPACT_AFTER",after.to_string()).output().unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let mut db = Store::open(&path, Default::default()).unwrap();
            assert_eq!(db.compact_layout().unwrap(), after);
            assert_eq!(db.info().unwrap(), info);
            assert_eq!(db.partitions().unwrap().through, if after { 2 } else { 0 });
            assert_page(&db, &expected);
            assert_eq!(db.commit(&row(2)).unwrap().sequence, 2);
        }
    }
}
