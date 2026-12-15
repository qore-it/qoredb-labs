use super::*;
use crate::{MirrorOptions, TierReadMode, TierRepairReport};
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::PathBuf;

fn prepare(mode: RecoveryMode) -> (tempfile::TempDir, StoreInfo, Vec<PathBuf>) {
    let (dir, db) = seed(mode);
    let mut db = db.with_tier_reads(TierReadMode::Frame).unwrap();
    let mut files = Vec::new();
    for _ in 0..2 {
        transfer(&db).install(&mut db).unwrap();
        let f = fs::read_dir(dir.path().join("tier"))
            .unwrap()
            .map(|f| f.unwrap().path())
            .find(|p| !files.contains(p))
            .unwrap();
        files.push(f);
    }
    let info = db.info().unwrap();
    fs::create_dir(dir.path().join("mirror")).unwrap();
    (dir, info, files)
}

fn repair(root: &Path, after: u64, limit: usize) -> Result<TierRepairReport> {
    Store::repair_tier(
        root.join("db"),
        StoreOptions::default(),
        &root.join("tier"),
        &root.join("mirror"),
        after,
        limit,
    )
}

fn open(root: &Path) -> Result<Store> {
    Store::open_bound(
        root.join("db"),
        StoreOptions::default(),
        Some(&root.join("tier")),
    )
}

fn second(root: &Path, file: &Path) -> PathBuf {
    root.join("mirror").join(file.file_name().unwrap())
}

fn damage(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    bytes[9] ^= 1;
    fs::write(path, bytes).unwrap();
}

#[test]
fn offline_steps_repair_missing_endpoints_without_moving_any_cut() {
    let (dir, info, files) = prepare(RecoveryMode::AllocatorSnapshot);
    let root = dir.path();
    let sizes: Vec<_> = files.iter().map(|p| p.metadata().unwrap().len()).collect();
    let total = sizes[0] + sizes[1];
    for (at, n) in [(1, 1), (5, 2), (0, 0), (0, 257)] {
        assert!(matches!(repair(root, at, n), Err(Error::Invalid(_))));
    }
    assert_eq!(fs::read_dir(root.join("mirror")).unwrap().count(), 0);
    let first = repair(root, 0, 1).unwrap();
    assert_eq!((first.after, first.through, first.next), (0, 2, Some(2)));
    assert_eq!(first.external_bytes, total);
    assert_eq!(
        (
            first.work.primary_read_bytes,
            first.work.mirror_read_bytes,
            first.work.written_bytes
        ),
        (sizes[0], sizes[0], sizes[0])
    );
    let name = second(root, &files[0]);
    let inode = name.metadata().unwrap().ino();
    let other = repair(root, 2, 1).unwrap();
    assert_eq!(
        (other.through, other.next, other.work.created),
        (4, None, 1)
    );
    assert_eq!(repair(root, 4, 1).unwrap().work.checked_ranges, 0);
    let again = repair(root, 0, 10).unwrap();
    assert_eq!(
        (
            again.work.written_bytes,
            again.work.primary_read_bytes,
            again.work.mirror_read_bytes
        ),
        (0, total, total)
    );
    assert_eq!(inode, name.metadata().unwrap().ino());
    fs::remove_file(&files[0]).unwrap();
    damage(&files[1]);
    assert!(open(root).is_err());
    let fixed = repair(root, 0, 2).unwrap();
    assert_eq!(
        (
            fixed.work.repaired_primary,
            fixed.work.created,
            fixed.work.written_bytes
        ),
        (2, 0, total)
    );
    assert_eq!(
        (fixed.work.primary_read_bytes, fixed.work.mirror_read_bytes),
        (total + sizes[1], total)
    );
    let mut db = open(root).unwrap();
    assert_eq!(db.info().unwrap(), info);
    assert_eq!(db.frame_index().unwrap().through, 4);
    for i in 1..=5 {
        assert_eq!(db.commit(&row(i)).unwrap().sequence, i);
    }
    assert_eq!(
        db.audit_page(db.pin(None).unwrap(), 0, PageLimits::default())
            .unwrap()
            .transactions,
        5
    );
    assert!(
        repair(root, 0, 2).is_err(),
        "must not race the publication owner"
    );
}

#[test]
fn neither_wrong_bytes_nor_unsafe_files_can_authorize_repair() {
    for case in 0..6 {
        let (dir, _, files) = prepare(RecoveryMode::Scan);
        let root = dir.path();
        let original = fs::read(&files[0]).unwrap();
        let a = &files[0];
        let b = second(root, a);
        let outside = root.join("unrelated");
        fs::write(&outside, &original).unwrap();
        match case {
            0 => {
                damage(a);
                fs::copy(a, &b).unwrap();
            }
            1 => {
                fs::remove_file(a).unwrap();
                fs::copy(&files[1], &b).unwrap();
            }
            2 => {
                symlink(&outside, &b).unwrap();
            }
            3 => {
                fs::hard_link(&outside, &b).unwrap();
            }
            4 => {
                fs::create_dir(&b).unwrap();
            }
            _ => {
                fs::remove_file(a).unwrap();
                symlink(&outside, a).unwrap();
                fs::copy(&outside, &b).unwrap();
            }
        }
        let snapshot = || [a, &b, &outside].map(|path| fs::read(path).ok());
        let before = snapshot();
        assert!(repair(root, 0, 2).is_err(), "{case}");
        assert_eq!(snapshot(), before);
        assert!(!second(root, &files[1]).exists());
    }
}

#[test]
fn wrong_length_mirror_is_renewed_without_reading_unbounded_bytes() {
    let (dir, _, files) = prepare(RecoveryMode::Scan);
    let b = second(dir.path(), &files[0]);
    fs::write(&b, b"short").unwrap();
    let r = repair(dir.path(), 0, 1).unwrap();
    assert_eq!((r.work.repaired_mirror, r.work.created), (1, 0));
    assert_eq!(r.work.mirror_read_bytes, r.work.written_bytes);
    assert_eq!(fs::read(b).unwrap(), fs::read(&files[0]).unwrap());
}

#[test]
fn corrupt_durable_proof_blocks_publication_even_with_good_whole_digest() {
    let (dir, _, _) = prepare(RecoveryMode::Scan);
    let db = open(dir.path()).unwrap();
    let tx = db.begin_write().unwrap();
    {
        let mut packs = tx.open_table(PACKS).unwrap();
        let mut record = packs.get(2).unwrap().unwrap().value().to_vec();
        *record.last_mut().unwrap() ^= 1;
        packs.insert(2, record.as_slice()).unwrap();
    }
    tx.commit().unwrap();
    drop(db);
    assert!(matches!(repair(dir.path(), 0, 1), Err(Error::Corrupt(_))));
    assert_eq!(fs::read_dir(dir.path().join("mirror")).unwrap().count(), 0);
}

#[test]
fn target_rebinding_or_a_changed_donor_prevents_installation() {
    for changed in [true, false] {
        let (dir, _, files) = prepare(RecoveryMode::Scan);
        let root = dir.path();
        let target = root.join("mirror");
        let db = open(root)
            .unwrap()
            .with_tier_mirror(&target, MirrorOptions::default())
            .unwrap();
        let tier = db.tier.as_ref().unwrap();
        let mirror = tier.mirror().unwrap();
        let loc = Locator::new(&fs::read(&files[0]).unwrap());
        let result = mirror.check(tier, loc, |_| {
            if changed {
                damage(&files[0]);
            } else {
                fs::rename(&target, root.join("retired")).unwrap();
                fs::create_dir(&target).unwrap();
            }
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        if !changed {
            assert_eq!(fs::read_dir(root.join("retired")).unwrap().count(), 0);
        }
    }
}

#[test]
fn a_foreign_staging_file_cannot_replace_a_damaged_copy() {
    let (dir, _, files) = prepare(RecoveryMode::Scan);
    let root = dir.path();
    repair(root, 0, 1).unwrap();
    let a = &files[0];
    damage(a);
    let wrong = fs::read(a).unwrap();
    let staged = root.join("tier").join(format!(
        ".qoredb-repair-{}",
        a.file_name().unwrap().to_str().unwrap()
    ));
    fs::write(&staged, &wrong).unwrap();
    assert!(matches!(repair(root, 0, 1), Err(Error::Corrupt(_))));
    assert_eq!(fs::read(&staged).unwrap(), wrong);
    assert_eq!(fs::read(a).unwrap(), wrong);
    assert_ne!(fs::read(second(root, a)).unwrap(), wrong);
}

#[test]
fn interruption_on_both_sides_of_repair_never_rewrites_a_verified_copy() {
    if let Some(path) = std::env::var_os("QDB_MIRROR_CHILD") {
        crate::tier::arm_mirror(std::env::var("QDB_MIRROR_FAULT").unwrap().parse().unwrap());
        repair(Path::new(&path), 0, 1).unwrap();
        panic!("crash not reached");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for point in 1..=3 {
            for replace in [false, true] {
                let (dir, info, files) = prepare(mode);
                let root = dir.path();
                let a = &files[0];
                let b = second(root, a);
                let good = fs::read(a).unwrap();
                if replace {
                    repair(root, 0, 1).unwrap();
                    damage(a);
                }
                let output=Command::new(std::env::current_exe().unwrap())
                    .args(["--exact","partition::external::tests::mirror::interruption_on_both_sides_of_repair_never_rewrites_a_verified_copy"])
                    .env("QDB_MIRROR_CHILD",root).env("QDB_MIRROR_FAULT",point.to_string()).output().unwrap();
                assert_eq!(output.status.signal(), Some(6), "{output:?}");
                let r = repair(root, 0, 1).unwrap();
                assert_eq!(r.work.written_bytes, 0);
                assert_eq!(
                    r.work.created + r.work.repaired_primary,
                    u64::from(point == 1)
                );
                assert_eq!(fs::read(&b).unwrap(), good);
                assert_eq!(fs::read(a).unwrap(), good);
                assert_eq!(fs::read_dir(root.join("tier")).unwrap().count(), 2);
                assert_eq!(fs::read_dir(root.join("mirror")).unwrap().count(), 1);
                assert_eq!(open(root).unwrap().info().unwrap(), info);
            }
        }
    }
}
