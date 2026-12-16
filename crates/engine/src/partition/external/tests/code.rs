use super::*;
use crate::{CodeRepairOptions, CodeRepairReport, TierReadMode, VersionId};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::PathBuf;
mod extent;
mod placement;
mod repair;
mod scrub;
mod window;

fn slot(root: &Path, n: usize) -> PathBuf {
    root.join("code").join(format!("slot-{n}"))
}

fn open(root: &Path, mode: TierReadMode) -> Result<Store> {
    Store::open_code(root.join("db"), Default::default(), &root.join("code"))?.with_tier_reads(mode)
}

fn setup(mode: RecoveryMode) -> (tempfile::TempDir, Vec<u8>) {
    let (dir, db) = seed(mode);
    let tx = db.db.begin_read().unwrap();
    let bytes = tx
        .open_table(PACKS)
        .unwrap()
        .get(2)
        .unwrap()
        .unwrap()
        .value()
        .to_vec();
    for i in 0..8 {
        fs::create_dir_all(slot(dir.path(), i)).unwrap();
    }
    (dir, bytes)
}

fn names(root: &Path, raw: &[u8]) -> [PathBuf; 4] {
    let loc = Locator::new(raw);
    loc.code_slots()
        .map(|slot_id| slot(root, slot_id).join(loc.code_name()))
}

fn point(db: &Store, seq: u64) -> Result<String> {
    let v = db
        .point(
            db.pin(None)?,
            "key",
            Selector::Exact(VersionId {
                transaction: seq,
                ordinal: 0,
            }),
        )?
        .unwrap();
    Ok(v.operation.payload().unwrap().into())
}

fn recover(root: &Path, opts: CodeRepairOptions<'_>) -> Result<CodeRepairReport> {
    Store::repair_code(
        root.join("db"),
        Default::default(),
        &root.join("code"),
        opts,
    )
}

fn damage(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    bytes[14] ^= 0x80;
    fs::write(path, bytes).unwrap();
}

#[test]
fn each_partial_four_way_publication_preserves_old_route_and_can_resume() {
    if let Some(path) = std::env::var_os("QDB_Q42_CRASH") {
        let mut db = open(Path::new(&path), TierReadMode::Frame).unwrap();
        crate::tier::arm_pool(std::env::var("QDB_Q42_INDEX").unwrap().parse().unwrap());
        transfer(&db).install(&mut db).unwrap();
        panic!("missed coded publication crash");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for count in 1u64..=4 {
            let (dir, raw) = setup(recovery);
            let root = dir.path();
            let out=Command::new(std::env::current_exe().unwrap()).args(["--exact",
                "partition::external::tests::code::each_partial_four_way_publication_preserves_old_route_and_can_resume"])
                .env("QDB_Q42_CRASH",root).env("QDB_Q42_INDEX",count.to_string()).output().unwrap();
            assert_eq!(out.status.signal(), Some(6), "{out:?}");
            let mut db = open(root, TierReadMode::Frame).unwrap();
            assert_eq!(db.tier().unwrap().through, 0);
            assert_eq!(db.frame_index().unwrap().through, 0);
            assert!(!db.tier_pool().unwrap().enabled);
            assert_eq!(
                names(root, &raw).iter().filter(|p| p.exists()).count() as u64,
                count
            );
            let old = db.db.begin_read().unwrap();
            let pinned = Frames::open(&old, db.tier.as_ref()).unwrap();
            transfer(&db).install(&mut db).unwrap();
            let status = db.tier_code().unwrap();
            let width = raw.len().div_ceil(2) as u64;
            assert_eq!((status.created, status.reused), (4 - count, count));
            assert_eq!(
                (status.readback_bytes, status.written_bytes),
                (4 * width, (4 - count) * width)
            );
            assert_eq!(db.frame_index().unwrap().through, 2);
            let current = db.db.begin_read().unwrap();
            let after = Frames::open(&current, db.tier.as_ref()).unwrap();
            assert_eq!(
                pinned.get(1).unwrap().value(),
                after.sparse(1).unwrap().value()
            );
            assert_eq!(db.commit(&row(2)).unwrap().sequence, 2);
        }
    }
}

#[test]
fn every_shard_is_required_for_transfer_and_both_witnesses_for_backfill() {
    for role in 0..4 {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = open(root, TierReadMode::Whole).unwrap();
        let stage = transfer(&db);
        damage(&names(root, &raw)[role]);
        assert!(matches!(stage.install(&mut db), Err(Error::Corrupt(_))));
        drop(db);
        let db = open(root, TierReadMode::Whole).unwrap();
        assert_eq!(db.tier().unwrap().through, 0);
        assert!(matches!(Transfer::prepare(&db), Err(Error::Corrupt(_))));
    }
    for role in 0..2 {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = open(root, TierReadMode::Whole).unwrap();
        transfer(&db).install(&mut db).unwrap();
        let mut db = db.with_tier_reads(TierReadMode::Frame).unwrap();
        let build = Backfill::prepare(&db).unwrap().unwrap();
        damage(&names(root, &raw)[role]);
        assert!(matches!(build.install(&mut db), Err(Error::Corrupt(_))));
        drop(db);
        let mut db = open(root, TierReadMode::Frame).unwrap();
        assert_eq!(db.frame_index().unwrap().through, 0);
        Backfill::prepare(&db)
            .unwrap()
            .unwrap()
            .install(&mut db)
            .unwrap();
        assert_eq!(db.frame_index().unwrap().through, 2);
        assert_eq!(point(&db, 1).unwrap(), "original 1");
    }
}

#[test]
fn every_surviving_pair_reads_the_exact_span_and_ignores_unassigned_copies() {
    for mode in [TierReadMode::Whole, TierReadMode::Frame, TierReadMode::Auto] {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = open(root, mode).unwrap();
        transfer(&db).install(&mut db).unwrap();
        let files = names(root, &raw);
        let slots = Locator::new(&raw).code_slots();
        let bytes = files.each_ref().map(|p| fs::read(p).unwrap());
        let end =
            u32::from_be_bytes(raw[raw.len() - 88..raw.len() - 84].try_into().unwrap()) as usize;
        for i in 0..4 {
            let other = slot(root, slots[i] ^ 1).join(files[i].file_name().unwrap());
            fs::write(other, &bytes[i]).unwrap();
        }
        assert_eq!(point(&db, 1).unwrap(), "original 1");
        let n = if mode == TierReadMode::Whole {
            raw.len()
        } else {
            end
        };
        let half = n.div_ceil(2) as u64;
        for i in 0..3 {
            for j in i + 1..4 {
                fs::remove_file(&files[i]).unwrap();
                fs::remove_file(&files[j]).unwrap();
                let before = db.tier_code().unwrap();
                assert_eq!(point(&db, 1).unwrap(), "original 1");
                let after = db.tier_code().unwrap();
                assert_eq!(after.shard_reads - before.shard_reads, 2);
                assert_eq!(after.pair_checks - before.pair_checks, 1);
                assert_eq!(after.read_bytes - before.read_bytes, 2 * half);
                for (role, &slot) in slots.iter().enumerate() {
                    let paid = after.slot_read_bytes[slot] - before.slot_read_bytes[slot];
                    assert_eq!(paid, if role == i || role == j { 0 } else { half });
                }
                for k in [i, j] {
                    fs::write(&files[k], &bytes[k]).unwrap();
                }
            }
        }
        for p in &files[..3] {
            fs::remove_file(p).unwrap();
        }
        assert!(matches!(
            point(&db, 1),
            Err(Error::Corrupt("no verified coded pair"))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        drop(db);
        assert!(open(root, mode).is_err());
        assert!(recover(root, Default::default()).is_err());
    }
}

#[test]
fn pairs_are_tried_without_rereading_an_invalid_piece() {
    let (dir, raw) = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = open(root, TierReadMode::Frame).unwrap();
    transfer(&db).install(&mut db).unwrap();
    let files = names(root, &raw);
    damage(&files[0]);
    assert_eq!(point(&db, 1).unwrap(), "original 1");
    let s = db.tier_code().unwrap();
    assert_eq!(
        (
            s.shard_reads,
            s.pair_checks,
            s.pair_rejections,
            s.verified_reads
        ),
        (3, 3, 2, 1)
    );
    damage(&files[1]);
    assert_eq!(point(&db, 1).unwrap(), "original 1");
    let t = db.tier_code().unwrap();
    assert_eq!(
        (
            t.shard_reads,
            t.pair_checks,
            t.pair_rejections,
            t.verified_reads
        ),
        (7, 9, 7, 2)
    );
    assert_eq!(s.read_bytes * 7, t.read_bytes * 3);
    assert_eq!(point(&db, 2).unwrap(), "original 2");
    let u = db.tier_code().unwrap();
    assert_eq!(u.pair_checks - t.pair_checks, 1);
    fs::write(&files[0], b"short").unwrap();
    fs::remove_file(&files[1]).unwrap();
    assert_eq!(point(&db, 1).unwrap(), "original 1");
    let v = db.tier_code().unwrap();
    assert_eq!(
        (v.invalid_lengths, v.missing, v.shard_reads - u.shard_reads),
        (1, 1, 2)
    );
    damage(&files[2]);
    assert!(
        db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
            .is_err()
    );
}

#[test]
fn both_parities_recover_a_large_transaction_with_multiple_versions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("db");
    for i in 0..8 {
        fs::create_dir_all(slot(root, i)).unwrap();
    }
    drop(Store::create(&path, Default::default()).unwrap());
    let mut store = open(root, TierReadMode::Frame).unwrap();
    let mut state = 4711u64;
    let payload: String = (0..240_000)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (b'!' + (state >> 32) as u8 % 90) as char
        })
        .collect();
    let mut request = row(1);
    request.mutations[0].operation = Operation::Put {
        payload: payload.clone(),
    };
    request.mutations.push(Mutation {
        entity: "companion".to_owned(),
        event_time: Some(i64::MIN),
        operation: Operation::Put {
            payload: "λ".into(),
        },
    });
    let ack = store.commit(&request).unwrap();
    store.commit(&row(2)).unwrap();
    let pin = store.pin(None).unwrap();
    let before = store.feed(pin, 0, PageLimits::default()).unwrap().items;
    let seal = Batch::prepare_with(&store, 2, 0, true).unwrap().unwrap();
    assert_eq!((seal.rows(), seal.converted()), (1, 1));
    assert!(seal.moved_bytes() > 65536);
    seal.install(&mut store).unwrap();
    let raw = store
        .db
        .begin_read()
        .unwrap()
        .open_table(PACKS)
        .unwrap()
        .get(1)
        .unwrap()
        .unwrap()
        .value()
        .to_vec();
    transfer(&store).install(&mut store).unwrap();
    for file in &names(root, &raw)[..2] {
        fs::remove_file(file).unwrap();
    }
    assert_eq!(point(&store, 1).unwrap(), payload);
    let counters = store.tier_code().unwrap();
    assert_eq!(
        (counters.missing, counters.shard_reads, counters.pair_checks),
        (2, 2, 1)
    );
    assert_eq!(store.commit(&request).unwrap(), ack);
    assert_eq!(
        store.feed(pin, 0, PageLimits::default()).unwrap().items,
        before
    );
    drop(store);
    let bill = recover(root, Default::default()).unwrap();
    assert_eq!(bill.members.iter().map(|s| s.created).sum::<u64>(), 2);
    assert_eq!(
        bill.members.iter().map(|s| s.written_bytes).sum::<u64>(),
        2 * bill.shard_bytes
    );
    let db = open(root, TierReadMode::Whole).unwrap();
    assert_eq!(
        db.feed(pin, 0, PageLimits::default()).unwrap().items,
        before
    );
}

#[test]
fn unsafe_or_rebound_slots_are_not_silent_erasures() {
    for fault in 0..3 {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = open(root, TierReadMode::Whole).unwrap();
        transfer(&db).install(&mut db).unwrap();
        let file = &names(root, &raw)[0];
        let other = root.join("substitute");
        match fault {
            0 => fs::hard_link(file, other).unwrap(),
            1 => {
                fs::rename(file, &other).unwrap();
                symlink(&other, file).unwrap();
            }
            _ => {
                let parent = file.parent().unwrap();
                fs::rename(parent, &other).unwrap();
                fs::create_dir(parent).unwrap();
            }
        }
        assert!(point(&db, 1).is_err());
        if fault < 2 {
            drop(db);
            assert!(recover(root, Default::default()).is_err());
        }
    }
}
