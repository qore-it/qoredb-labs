use super::*;
use crate::DomainStore;
mod bounded;

fn setup_domain(mode: RecoveryMode, n: usize) -> tempfile::TempDir {
    let (dir, _) = setup(mode);
    let root = dir.path();
    let mut db = seed_extents(root, 16, 8, CodePlacement::Window);
    stage(&db).install(&mut db).unwrap();
    stage(&db).install(&mut db).unwrap();
    drop(db);
    let build = DomainStore::build(
        &root.join("db"),
        &root.join("code"),
        &root.join("domains"),
        n,
    )
    .unwrap();
    assert_eq!((build.layout.ranges, build.layout.extents), (16, 2));
    assert_eq!(
        build.layout.coded_bytes,
        n as u64 * build.layout.group_bytes
    );
    assert_eq!(build.written_bytes, build.readback_bytes);
    assert_eq!(build.written_bytes, build.layout.coded_bytes);
    dir
}

fn bind(root: &Path, n: usize) -> Result<DomainStore> {
    DomainStore::open(&root.join("db"), &root.join("domains"), n)
}

fn slot_of(root: &Path, i: usize) -> PathBuf {
    root.join("domains").join(format!("slot-{i}"))
}

fn hide(root: &Path, group: usize, restore: bool) {
    for i in 2 * group..2 * group + 2 {
        let dir = slot_of(root, i);
        let hidden = root.join(format!("detached-{i}"));
        if restore {
            fs::rename(hidden, dir).unwrap();
        } else {
            fs::rename(dir, hidden).unwrap();
        }
    }
}

fn clear(root: &Path, group: usize) {
    for i in 2 * group..2 * group + 2 {
        for e in fs::read_dir(slot_of(root, i)).unwrap() {
            fs::remove_file(e.unwrap().path()).unwrap();
        }
    }
}

#[test]
fn domain_every_surviving_basis_reads_real_versions_and_audits() {
    for n in [4, 5, 6] {
        let dir = setup_domain(RecoveryMode::Scan, n);
        let root = dir.path();
        if n == 4 {
            for i in 0..8 {
                for e in fs::read_dir(slot(root, i)).unwrap() {
                    let e = e.unwrap();
                    assert_eq!(
                        fs::read(e.path()).unwrap(),
                        fs::read(slot_of(root, i).join(e.file_name())).unwrap()
                    );
                }
            }
        }
        for a in 0..n {
            hide(root, a, false);
            for b in a + 1..n {
                hide(root, b, false);
                let db = bind(root, n).unwrap();
                assert_eq!(db.missing(), (1 << a) | (1 << b));
                let before = db.io();
                for seq in 1..=18 {
                    assert_eq!(point(db.reader(), seq).unwrap(), format!("original {seq}"));
                }
                let io = db.io().since(before);
                assert_eq!(
                    (io.checks, io.rejected, io.reads),
                    (18, 0, 18 * (n - 2) as u64)
                );
                for s in [2 * a, 2 * a + 1, 2 * b, 2 * b + 1] {
                    assert_eq!(io.slot_bytes[s], 0);
                }
                let cut = db.reader().pin(None).unwrap();
                assert_eq!(
                    db.reader()
                        .audit_page(cut, 0, Default::default())
                        .unwrap()
                        .transactions,
                    18
                );
                drop(db);
                hide(root, b, true);
            }
            hide(root, a, true);
        }
    }
}

#[test]
fn domain_paged_repair_preserves_the_cut_during_appends_and_revalidates_on_return() {
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        let dir = setup_domain(mode, 6);
        let root = dir.path();
        hide(root, 4, false);
        clear(root, 2);
        let db = bind(root, 6).unwrap();
        let worker = db.repairer();
        for fields in [
            (4, 4, 0, 1),
            (6, 4, 0, 1),
            (2, 4, 2, 1),
            (2, 4, 0, 0),
            (2, 1, 0, 1),
        ] {
            assert!(
                worker
                    .repair(fields.0, fields.1, fields.2, fields.3)
                    .is_err()
            );
        }
        let cut = db.reader().pin(None).unwrap();
        let start = worker.repair(2, 4, 0, 1).unwrap();
        assert_eq!(start.next, Some(10));
        assert_eq!(start.ranges, 8);
        drop((worker, db));
        let mut db = bind(root, 6).unwrap();
        let handle = db.repairer();
        let job = std::thread::spawn(move || handle.repair(2, 4, 10, 1).unwrap());
        let one = db.commit(&row(19)).unwrap();
        assert_eq!(one, db.commit(&row(19)).unwrap());
        let second = job.join().unwrap();
        assert_eq!(second.through, 18);
        assert!(second.next.is_none());
        let h = db.layout().group_bytes;
        assert_eq!(start.written_bytes + second.written_bytes, h);
        assert_eq!(start.donor_bytes + second.donor_bytes, 4 * h);
        assert_eq!(start.readback_bytes + second.readback_bytes, h);
        assert_eq!(
            db.reader()
                .audit_page(cut, 0, Default::default())
                .unwrap()
                .transactions,
            18
        );
        let again = db.repairer().repair(2, 4, 0, 2).unwrap();
        assert_eq!((again.written_bytes, again.target_read_bytes), (0, h));
        drop(db);
        hide(root, 4, true);
        let db = bind(root, 6).unwrap();
        let back = db.repairer().check_group(4, 0, 2).unwrap();
        assert_eq!(
            (back.written_bytes, back.target_read_bytes, back.donor_bytes),
            (0, h, 3 * h)
        );
        assert_eq!(point(db.reader(), 19).unwrap(), "original 19");
        drop(db);
        let old = open(root, TierReadMode::Frame).unwrap();
        assert_eq!(point(&old, 19).unwrap(), "original 19");
    }
}

#[test]
fn domain_foreign_routes_missing_groups_and_damaged_seal_are_refused() {
    let dir = setup_domain(RecoveryMode::Scan, 5);
    let root = dir.path();
    let dest = root.join("domains");
    let create = |path: &Path, n| DomainStore::build(&root.join("db"), &root.join("code"), path, n);
    assert!(create(&dest, 5).is_err());
    assert!(create(&root.join("db/other"), 5).is_err());
    assert!(create(&root.join("outside"), 7).is_err());
    assert!(!root.join("outside").exists());
    for n in [3, 4, 6, 7] {
        assert!(bind(root, n).is_err());
    }
    let alternate = setup_domain(RecoveryMode::Scan, 5);
    assert!(DomainStore::open(&alternate.path().join("db"), &dest, 5).is_err());
    hide(root, 0, false);
    hide(root, 1, false);
    hide(root, 2, false);
    assert!(bind(root, 5).is_err());
    hide(root, 2, true);
    assert!(bind(root, 5).is_ok());
    damage(&dest.join("domain.json"));
    assert!(bind(root, 5).is_err());
}

#[test]
fn domain_bad_helper_cannot_replace_a_target_even_when_the_original_tier_exists() {
    let dir = setup_domain(RecoveryMode::Scan, 6);
    let root = dir.path();
    hide(root, 5, false);
    clear(root, 4);
    let db = bind(root, 6).unwrap();
    for i in 0..2 {
        for e in fs::read_dir(slot_of(root, i)).unwrap() {
            let path = e.unwrap().path();
            let mut bytes = fs::read(&path).unwrap();
            bytes.fill(0);
            fs::write(&path, bytes).unwrap();
        }
    }
    assert!(matches!(
        db.repairer().repair(4, 5, 0, 2),
        Err(Error::Corrupt(_))
    ));
    for i in [8, 9] {
        assert_eq!(fs::read_dir(slot_of(root, i)).unwrap().count(), 0);
    }
    assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    drop(db);
    assert!(bind(root, 6).is_err());
    assert!(open(root, TierReadMode::Frame).is_ok());
}

#[test]
fn domain_repair_crashes_reuse_only_verified_staging() {
    if let Some(path) = std::env::var_os("QDB_DOMAIN_ABORT") {
        let db = bind(Path::new(&path), 6).unwrap();
        crate::tier::arm_mirror(std::env::var("QDB_DOMAIN_STOP").unwrap().parse().unwrap());
        db.repairer().repair(1, 2, 0, 2).unwrap();
        panic!("repair missed crash point")
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for point in 1..=3 {
            let dir = setup_domain(mode, 6);
            let root = dir.path();
            hide(root, 2, false);
            clear(root, 1);
            let r = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(
                        module_path!(),
                        "::domain_repair_crashes_reuse_only_verified_staging"
                    )
                    .split_once("::")
                    .unwrap()
                    .1,
                ])
                .env("QDB_DOMAIN_ABORT", root)
                .env("QDB_DOMAIN_STOP", point.to_string())
                .output()
                .unwrap();
            assert_eq!(r.status.signal(), Some(6), "{r:?}");
            let db = bind(root, 6).unwrap();
            let bill = db.repairer().repair(1, 2, 0, 2).unwrap();
            assert!(bill.written_bytes < db.layout().group_bytes);
            assert_eq!(bill.ranges, 16);
            assert_eq!(
                bill.readback_bytes + bill.target_read_bytes,
                db.layout().group_bytes
            );
            drop(db);
            hide(root, 2, true);
            let all = bind(root, 6).unwrap();
            assert_eq!(all.repairer().check_group(1, 0, 2).unwrap().ranges, 16);
        }
    }
}
