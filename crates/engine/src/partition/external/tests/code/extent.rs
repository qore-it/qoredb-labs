use super::*;
use crate::CodePlacement;
use sha2::{Digest, Sha256};

#[cfg(feature = "domain-trial")]
mod domains;
mod reflink;

fn seed_extents(root: &Path, n: u64, width: usize, mode: CodePlacement) -> Store {
    let mut db = open(root, TierReadMode::Frame)
        .unwrap()
        .with_code_placement(mode)
        .unwrap()
        .with_code_extents(width)
        .unwrap();
    for i in 6..=n + 2 {
        db.commit(&row(i)).unwrap();
    }
    for _ in 2..n {
        Batch::prepare(&db, 1, 0)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
    }
    db
}

fn stage(db: &Store) -> ExtentTransfer {
    ExtentTransfer::prepare(db, Default::default()).unwrap()
}

#[test]
fn grouped_install_rechecks_the_entire_local_source_and_preserves_pins() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let mut db = seed_extents(dir.path(), 19, 9, CodePlacement::Window);
    let read = db.db.begin_read().unwrap();
    let before = Frames::open(&read, db.tier.as_ref()).unwrap();
    let a = stage(&db);
    let stale = stage(&db);
    assert_eq!(a.work.len(), 9);
    assert_eq!(a.work[0].visible, 9);
    assert_eq!(a.work.iter().map(|w| w.loaded).sum::<u64>(), 16);
    let hints = a.work.last().unwrap().next;
    db.commit(&row(22)).unwrap();
    Batch::prepare(&db, 1, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    a.install(&mut db).unwrap();
    assert!(matches!(stale.install(&mut db), Err(Error::Invalid(_))));
    assert_eq!(db.code_extents().unwrap().external_ranges, 9);
    let b = ExtentTransfer::prepare(&db, hints).unwrap();
    assert_eq!(b.work.iter().map(|w| w.loaded).sum::<u64>(), 3);
    b.install(&mut db).unwrap();
    let c = stage(&db);
    assert_eq!(c.work.len(), 2);
    c.install(&mut db).unwrap();
    let current = db.db.begin_read().unwrap();
    let after = Frames::open(&current, db.tier.as_ref()).unwrap();
    for key in 1..=21 {
        assert_eq!(
            before.get(key).unwrap().value(),
            after.sparse(key).unwrap().value()
        );
    }
    let report = db.code_extents().unwrap();
    assert_eq!(
        (
            report.extents,
            report.external_ranges,
            report.reference_bytes
        ),
        (3, 20, 1520)
    );
    assert_eq!(report.coded_bytes, db.tier_code().unwrap().written_bytes);
    assert_eq!(report.files, db.tier_code().unwrap().created);
    assert_eq!(db.frame_index().unwrap().ranges, 20);
    assert_eq!(
        db.audit_page(db.pin(None).unwrap(), 0, Default::default())
            .unwrap()
            .transactions,
        22
    );
    assert_eq!(db.commit(&row(1)).unwrap().sequence, 1);
}

#[test]
fn a_late_source_change_aborts_every_prior_locator_in_the_transaction() {
    let (dir, _) = setup(RecoveryMode::AllocatorSnapshot);
    let mut db = seed_extents(dir.path(), 6, 6, CodePlacement::Cycle);
    let prepared = stage(&db);
    let write = db.begin_write().unwrap();
    let old = {
        let mut table = write.open_table(PACKS).unwrap();
        let bytes = table.get(8).unwrap().unwrap().value().to_vec();
        let mut damaged = bytes.clone();
        damaged[8] ^= 1;
        table.insert(8, damaged.as_slice()).unwrap();
        bytes
    };
    write.commit().unwrap();
    assert!(matches!(prepared.install(&mut db), Err(Error::Corrupt(_))));
    let tx = db.begin_write().unwrap();
    tx.open_table(PACKS)
        .unwrap()
        .insert(8, old.as_slice())
        .unwrap();
    tx.commit().unwrap();
    drop(db);
    let db = open(dir.path(), TierReadMode::Frame).unwrap();
    assert_eq!(db.code_extents().unwrap().width, 0);
    assert_eq!(db.tier().unwrap().partitions, 0);
    assert_eq!(point(&db, 2).unwrap(), "original 2");
}

#[test]
fn every_interrupted_slot_and_catalog_step_preserves_one_whole_prefix() {
    if let Some(path) = std::env::var_os("QDB_EXTEND_ABORT") {
        let point = std::env::var("QDB_EXTEND_POINT")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let mut db = open(Path::new(&path), TierReadMode::Frame).unwrap();
        if point <= 8 {
            crate::tier::arm_pool(point);
        } else {
            ABORT.set((point - 8) as u8);
        }
        stage(&db).install(&mut db).unwrap();
        panic!("missed extent crash boundary");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for index in 1..=11 {
            let (dir, _) = setup(mode);
            let root = dir.path();
            let mut db = seed_extents(root, 17, 8, CodePlacement::Cycle);
            stage(&db).install(&mut db).unwrap();
            let status = db.code_extents().unwrap();
            assert_eq!(
                (status.extents, status.files, status.external_ranges),
                (1, 8, 8)
            );
            drop(db);
            let child=Command::new(std::env::current_exe().unwrap())
                .args(["--exact","partition::external::tests::code::extent::every_interrupted_slot_and_catalog_step_preserves_one_whole_prefix"])
                .env("QDB_EXTEND_ABORT",root).env("QDB_EXTEND_POINT",index.to_string()).output().unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let mut db = open(root, TierReadMode::Frame).unwrap();
            if index < 11 {
                assert_eq!(db.code_extents().unwrap(), status);
                stage(&db).install(&mut db).unwrap();
                assert_eq!(db.tier_code().unwrap().reused, index.min(8));
            }
            let done = db.code_extents().unwrap();
            assert_eq!(
                (done.extents, done.files, done.external_ranges),
                (2, 16, 16)
            );
            assert_eq!(db.frame_index().unwrap().ranges, 16);
            assert_eq!(db.code_placement().unwrap().mode, CodePlacement::Cycle);
            assert_eq!(
                db.audit_page(db.pin(None).unwrap(), 0, Default::default())
                    .unwrap()
                    .transactions,
                19
            );
            assert_eq!(point(&db, 8).unwrap(), "original 8");
        }
    }
}

#[test]
fn proofs_bind_offsets_and_extent_membership_and_repair_will_not_split_files() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = seed_extents(root, 9, 5, CodePlacement::Balanced);
    stage(&db).install(&mut db).unwrap();
    stage(&db).install(&mut db).unwrap();
    let read = db.db.begin_read().unwrap();
    let routes = marker(&read.open_table(METADATA).unwrap())
        .unwrap()
        .unwrap();
    let record = read
        .open_table(PACKS)
        .unwrap()
        .get(5)
        .unwrap()
        .unwrap()
        .value()
        .to_vec();
    let mut raw = record.clone();
    for i in record.len() - 108..record.len() {
        raw[i] ^= 1;
        assert!(proof::Entry::parse(&routes, 5, &raw).is_err());
        raw[i] ^= 1;
    }
    let mut entry = proof::Entry::parse(&routes, 5, &raw).unwrap().loc;
    let off = raw.len() - 108;
    raw[off + 40] = 255;
    let mut hash = Sha256::new();
    hash.update(b"qoredb/tier-proof/v1");
    hash.update(routes.sealed.id.0);
    hash.update(5u64.to_be_bytes());
    hash.update(&raw[..raw.len() - 32]);
    raw[off + 76..].copy_from_slice(&hash.finalize());
    assert!(proof::Entry::parse(&routes, 5, &raw).is_err());
    let mut walk = crate::partition::extent::Walk::start(routes.extent.unwrap());
    entry.extent.as_mut().unwrap().index = 0;
    assert!(walk.visit(5, entry).is_ok());
    assert!(walk.finish(routes.extent.unwrap()).is_err());
    drop((read, db));
    let opts = |after, ranges| CodeRepairOptions {
        after,
        ranges,
        ..Default::default()
    };
    assert!(recover(root, opts(0, 4)).is_err());
    assert!(recover(root, opts(4, 9)).is_err());
    let page = recover(root, opts(0, 7)).unwrap();
    assert_eq!(
        (page.through, page.scanned_ranges, page.next),
        (7, 5, Some(7))
    );
    let last = recover(root, opts(7, 4)).unwrap();
    assert_eq!(
        (last.through, last.scanned_ranges, last.next),
        (11, 4, None)
    );
}

#[test]
fn a_changed_slot_witness_prevents_catalog_installation() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = seed_extents(root, 9, 8, CodePlacement::Cycle);
    let next = stage(&db);
    let file = fs::read_dir(slot(root, 7))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let copy = file.with_extension("saved");
    fs::rename(&file, &copy).unwrap();
    fs::copy(copy, &file).unwrap();
    assert!(matches!(next.install(&mut db), Err(Error::Corrupt(_))));
    drop(db);
    let db = open(root, TierReadMode::Whole).unwrap();
    assert_eq!(db.code_extents().unwrap().external_ranges, 0);
    assert_eq!(point(&db, 1).unwrap(), "original 1");
}

#[test]
fn a_failed_parallel_unit_cannot_advance_a_shared_sweep() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = seed_extents(root, 16, 4, CodePlacement::Cycle);
    for _ in 0..4 {
        stage(&db).install(&mut db).unwrap();
    }
    let read = db.db.begin_read().unwrap();
    let routes = marker(&read.open_table(METADATA).unwrap())
        .unwrap()
        .unwrap();
    let table = read.open_table(PACKS).unwrap();
    let record = table.get(11).unwrap().unwrap();
    let loc = proof::Entry::parse(&routes, 11, record.value())
        .unwrap()
        .loc;
    for slot_id in loc.code_slots().into_iter().take(3) {
        fs::remove_file(slot(root, slot_id).join(loc.code_name())).unwrap();
    }
    let turn = db.scrub_batch(Default::default(), None, None, 4, 4);
    assert!(matches!(turn, Err(Error::Corrupt(_))));
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
}
