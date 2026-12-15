use super::*;
use crate::{PoolRepairOptions, PoolRepairReport, TierReadMode, VersionId};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::PathBuf;

fn slot(root: &Path, n: usize) -> PathBuf {
    root.join("pool").join(format!("slot-{n}"))
}

fn setup(mode: RecoveryMode) -> tempfile::TempDir {
    let (dir, db) = seed(mode);
    drop(db);
    for i in 0..8 {
        fs::create_dir_all(slot(dir.path(), i)).unwrap();
    }
    dir
}

fn bind(root: &Path, mode: TierReadMode) -> Store {
    Store::open_pool(root.join("db"), StoreOptions::default(), &root.join("pool"))
        .unwrap()
        .with_tier_reads(mode)
        .unwrap()
}

fn repair(root: &Path, request: PoolRepairOptions<'_>) -> Result<PoolRepairReport> {
    Store::repair_pool(
        root.join("db"),
        StoreOptions::default(),
        &root.join("pool"),
        request,
    )
}

fn triples(root: &Path) -> [PathBuf; 3] {
    let mut entries: Vec<_> = (0..8)
        .flat_map(|i| {
            fs::read_dir(slot(root, i))
                .unwrap()
                .map(|e| e.unwrap().path())
        })
        .collect();
    assert_eq!(entries.len(), 3);
    let p = entries.pop().unwrap();
    let loc = Locator::new(&fs::read(&p).unwrap());
    let names = loc
        .slots()
        .map(|i| slot(root, i).join(p.file_name().unwrap()));
    assert!(names.contains(&p) && entries.iter().all(|e| names.contains(e)));
    names
}

fn point(db: &Store, seq: u64) -> Result<String> {
    let answer = db
        .point(
            db.pin(None)?,
            "key",
            Selector::Exact(VersionId {
                transaction: seq,
                ordinal: 0,
            }),
        )?
        .unwrap();
    Ok(answer.operation.payload().unwrap().to_string())
}

fn damage(file: &Path) {
    let mut bytes = fs::read(file).unwrap();
    bytes[12] ^= 1;
    fs::write(file, bytes).unwrap();
}

#[test]
fn every_partial_publication_is_reused_only_after_verification() {
    if let Some(root) = std::env::var_os("QDB_POOL_CHILD") {
        let mut db = bind(Path::new(&root), TierReadMode::Frame);
        crate::tier::arm_pool(std::env::var("QDB_POOL_CRASH").unwrap().parse().unwrap());
        transfer(&db).install(&mut db).unwrap();
        panic!("did not abort");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for n in 1..=3 {
            let dir = setup(recovery);
            let root = dir.path();
            let out=Command::new(std::env::current_exe().unwrap()).args(["--exact",
                "partition::external::tests::pool::every_partial_publication_is_reused_only_after_verification"])
                .env("QDB_POOL_CHILD",root).env("QDB_POOL_CRASH",n.to_string()).output().unwrap();
            assert_eq!(out.status.signal(), Some(6), "{out:?}");
            let mut db = bind(root, TierReadMode::Frame);
            assert_eq!(db.tier().unwrap().through, 0);
            assert_eq!(db.frame_index().unwrap().through, 0);
            assert_eq!(point(&db, 1).unwrap(), "original 1");
            let old = db.db.begin_read().unwrap();
            let frames = Frames::open(&old, db.tier.as_ref()).unwrap();
            transfer(&db).install(&mut db).unwrap();
            triples(root);
            let s = db.tier_pool().unwrap();
            assert_eq!(
                (s.reused, s.created, s.readback_bytes),
                (n, 3 - n, 3 * s.external_bytes)
            );
            assert_eq!(s.written_bytes, (3 - n) * s.external_bytes);
            assert_eq!(db.frame_index().unwrap().through, 2);
            assert_eq!(db.commit(&row(1)).unwrap().sequence, 1);
            let snapshot = db.db.begin_read().unwrap();
            let current = Frames::open(&snapshot, db.tier.as_ref()).unwrap();
            assert_eq!(
                frames.sparse(1).unwrap().value(),
                current.sparse(1).unwrap().value()
            );
        }
    }
}

#[test]
fn a_changed_staged_file_cannot_publish_even_with_two_good_copies() {
    for index in 0..3 {
        let dir = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = bind(root, TierReadMode::Whole);
        let job = transfer(&db);
        damage(&triples(root)[index]);
        assert!(matches!(job.install(&mut db), Err(Error::Corrupt(_))));
        drop(db);
        let db = bind(root, TierReadMode::Whole);
        assert_eq!(db.tier().unwrap().through, 0);
        assert_eq!(point(&db, 2).unwrap(), "original 2");
        assert!(matches!(Transfer::prepare(&db), Err(Error::Corrupt(_))));
    }
}

#[test]
fn selected_frame_and_whole_retries_charge_all_rejected_bytes() {
    for mode in [TierReadMode::Whole, TierReadMode::Frame, TierReadMode::Auto] {
        let dir = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = bind(root, mode);
        transfer(&db).install(&mut db).unwrap();
        let [first, second, third] = triples(root);
        assert_eq!(point(&db, 2).unwrap(), "original 2");
        let before = db.tier_pool().unwrap();
        let bytes = fs::read(&first).unwrap();
        let selected = if mode == TierReadMode::Whole {
            bytes.len()
        } else {
            let footer = bytes.len() - 88;
            u32::from_be_bytes(bytes[footer..footer + 4].try_into().unwrap()) as usize
        } as u64;
        damage(&first);
        fs::remove_file(&second).unwrap();
        assert_eq!(point(&db, 1).unwrap(), "original 1");
        let after = db.tier_pool().unwrap();
        assert_eq!(
            (
                after.read_attempts - before.read_attempts,
                after.verified_reads - before.verified_reads
            ),
            (3, 1)
        );
        assert_eq!((after.missing, after.corrupt, after.failovers), (1, 1, 1));
        assert_eq!(
            (after.rejected_bytes, after.read_bytes - before.read_bytes),
            (selected, selected * 2)
        );
        if mode == TierReadMode::Auto {
            assert_eq!(db.tier_cache().unwrap().hits, 1);
        }
        let extra = root.join("pool").join(first.file_name().unwrap());
        fs::write(extra, &bytes).unwrap();
        damage(&third);
        assert!(matches!(point(&db, 1), Err(Error::Corrupt(_))));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        drop(db);
        assert!(repair(root, Default::default()).is_err());
        assert!(!second.exists());
    }
}

#[test]
fn full_scrub_recovers_two_files_and_selective_repair_skips_unrelated_ranges() {
    let dir = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = bind(root, TierReadMode::Whole);
    transfer(&db).install(&mut db).unwrap();
    let [first, second, third] = triples(root);
    let body = fs::read(&first).unwrap();
    let n = body.len() as u64;
    let slots = Locator::new(&body).slots();
    let third_id = third.metadata().unwrap().ino();
    drop(db);
    fs::remove_file(&first).unwrap();
    damage(&second);
    let excluded = (0..8).find(|i| !slots.contains(i)).unwrap();
    let single = |slot: usize| PoolRepairOptions {
        member: Some(slot as u8),
        ..Default::default()
    };
    let skipped = repair(root, single(excluded)).unwrap();
    assert_eq!(
        (
            skipped.scanned_ranges,
            skipped.selected_ranges,
            skipped.through
        ),
        (1, 0, 2)
    );
    assert!(skipped.members.iter().all(|s| *s == Default::default()));
    let restored = repair(root, single(slots[0])).unwrap();
    let [a, b, c] = slots.map(|i| restored.members[i]);
    assert_eq!(
        (a.read_bytes, a.created, a.written_bytes, a.readback_bytes),
        (0, 1, n, n)
    );
    assert_eq!(
        (b.damaged, b.read_bytes, b.written_bytes, c.read_bytes),
        (1, n, 0, n)
    );
    assert_ne!(fs::read(&second).unwrap(), body);
    let healthy = repair(root, single(slots[0])).unwrap();
    assert_eq!(healthy.members.iter().map(|s| s.checked).sum::<u64>(), 1);
    assert_eq!(healthy.members[slots[0]].read_bytes, n);
    fs::remove_file(&first).unwrap();
    let full = repair(root, Default::default()).unwrap();
    assert_eq!(
        (
            full.members[slots[0]].created,
            full.members[slots[1]].repaired
        ),
        (1, 1)
    );
    for p in [&first, &second, &third] {
        assert_eq!(fs::read(p).unwrap(), body);
    }
    assert_eq!(third.metadata().unwrap().ino(), third_id);
}

#[test]
fn unsafe_links_and_replaced_directories_are_not_failover_candidates() {
    for kind in 0..3 {
        let dir = setup(RecoveryMode::Scan);
        let root = dir.path();
        let mut db = bind(root, TierReadMode::Auto);
        transfer(&db).install(&mut db).unwrap();
        let [first, second, _] = triples(root);
        fs::remove_file(&first).unwrap();
        match kind {
            0 => symlink(&second, &first).unwrap(),
            1 => fs::hard_link(&second, &first).unwrap(),
            _ => {
                let slot = first.parent().unwrap();
                fs::rename(slot, root.join("old")).unwrap();
                fs::create_dir(slot).unwrap();
            }
        }
        assert!(matches!(
            point(&db, 1),
            Err(Error::Corrupt(_) | Error::Storage(_))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn balanced_repair_uses_only_assigned_donors_and_charges_bad_attempts() {
    let dir = setup(RecoveryMode::Scan);
    let root = dir.path();
    let mut db = bind(root, TierReadMode::Whole);
    transfer(&db).install(&mut db).unwrap();
    drop(db);
    let [first, second, third] = triples(root);
    let original = fs::read(&first).unwrap();
    let [target, a, b] = Locator::new(&original).slots();
    let bytes = original.len() as u64;
    let request = PoolRepairOptions {
        member: Some(target as u8),
        ..Default::default()
    };
    let rebuild = |request, load| {
        Store::repair_pool_balanced(
            root.join("db"),
            Default::default(),
            &root.join("pool"),
            request,
            load,
        )
    };
    assert!(rebuild(Default::default(), [0; 8]).is_err());
    let mut prior = [0; 8];
    prior[target] = 123;
    prior[a] = u64::MAX - 1;
    prior[b] = 100;
    let healthy = rebuild(request, prior).unwrap();
    assert_eq!(healthy.donor_load, prior);
    assert_eq!(healthy.page.members[target].read_bytes, bytes);
    fs::remove_file(&first).unwrap();
    let clean = rebuild(request, prior).unwrap();
    prior[b] += bytes;
    assert_eq!(clean.donor_load, prior);
    assert_eq!(clean.page.members[a].checked, 0);
    assert_eq!(clean.page.members[b].read_bytes, bytes);
    damage(&first);
    damage(&third);
    let recovered = rebuild(request, prior).unwrap();
    prior[a] = u64::MAX;
    prior[b] += bytes;
    assert_eq!(recovered.donor_load, prior);
    assert_eq!(recovered.page.members[b].damaged, 1);
    assert_eq!(recovered.page.members[target].repaired, 1);
    assert_eq!(fs::read(&first).unwrap(), original);
    assert_ne!(fs::read(&third).unwrap(), original);
    fs::remove_file(&first).unwrap();
    fs::remove_file(second).unwrap();
    assert!(matches!(rebuild(request, [0; 8]), Err(Error::Corrupt(_))));
    assert!(!first.exists());
}

#[test]
fn seed_source_is_mandatory_even_if_a_previous_pass_populated_all_members() {
    let dir = setup(RecoveryMode::Scan);
    let root = dir.path();
    let src = root.join("tier");
    let mut db = Store::open_bound(root.join("db"), StoreOptions::default(), Some(&src)).unwrap();
    transfer(&db).install(&mut db).unwrap();
    let path = fs::read_dir(&src).unwrap().next().unwrap().unwrap().path();
    let n = path.metadata().unwrap().len();
    drop(db);
    let options = PoolRepairOptions {
        source_dir: Some(&src),
        ..Default::default()
    };
    let first = repair(root, options).unwrap();
    assert_eq!(first.source_read_bytes, n);
    assert_eq!(
        first.members.iter().map(|s| s.written_bytes).sum::<u64>(),
        n * 3
    );
    let copies = triples(root);
    let before = copies.each_ref().map(|p| p.metadata().unwrap().ino());
    damage(&path);
    assert!(matches!(repair(root, options), Err(Error::Corrupt(_))));
    assert_eq!(
        copies.each_ref().map(|p| p.metadata().unwrap().ino()),
        before
    );
    let mut db = bind(root, TierReadMode::Frame);
    Backfill::prepare(&db)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    assert_eq!(point(&db, 1).unwrap(), "original 1");
}
