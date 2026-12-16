use super::*;
use crate::ReflinkWork;
use std::fs::File;

fn supports_clone(source: &Path, dest: &Path) -> bool {
    #[cfg(not(any(target_arch = "sparc", target_arch = "sparc64")))]
    {
        let old = File::open(source).unwrap();
        let new = File::create_new(dest).unwrap();
        match rustix::fs::ioctl_ficlone(&new, &old) {
            Ok(()) => true,
            Err(rustix::io::Errno::NOTTY | rustix::io::Errno::OPNOTSUPP) => false,
            Err(e) => panic!("unexpected clone probe failure: {e}"),
        }
    }
    #[cfg(any(target_arch = "sparc", target_arch = "sparc64"))]
    {
        let _ = (source, dest);
        false
    }
}

fn heal(root: &Path, after: u64) -> Result<CodeRepairReport> {
    Store::repair_code_reflink(
        root.join("db"),
        Default::default(),
        &root.join("code"),
        CodeRepairOptions {
            after,
            ..Default::default()
        },
    )
}

#[test]
fn reflink_requires_a_selected_or_inherited_grouped_layout() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    assert!(matches!(
        open(root, TierReadMode::Frame)
            .unwrap()
            .with_reflink_repair(),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(heal(root, 0), Err(Error::Invalid(_))));
    let mut db = seed_extents(root, 8, 8, CodePlacement::Cycle)
        .with_reflink_repair()
        .unwrap();
    stage(&db).install(&mut db).unwrap();
    let end = db.code_extents().unwrap().external_through;
    let step = db.scrub_step(Default::default(), None, None).unwrap();
    assert_eq!(step.bill.reflink, Some(ReflinkWork::default()));
    drop(db);
    assert!(matches!(heal(root, 2), Err(Error::Invalid(_))));
    let last = heal(root, end).unwrap();
    assert_eq!(last.scanned_ranges, 0);
    assert_eq!(last.reflink, Some(ReflinkWork::default()));
    let db = open(root, TierReadMode::Whole).unwrap();
    assert_eq!(
        db.scrub_step(Default::default(), None, None)
            .unwrap()
            .bill
            .reflink,
        None
    );
}

#[test]
fn reflink_process_loss_never_exposes_a_partial_patch() {
    if let Some(path) = std::env::var_os("QDB_REFLINK_ABORT") {
        let n = std::env::var("QDB_REFLINK_POINT").unwrap().parse().unwrap();
        crate::tier::arm_mirror(n);
        if n % 2 == 0 {
            heal(Path::new(&path), 0).unwrap();
        } else {
            let db = open(Path::new(&path), TierReadMode::Frame)
                .unwrap()
                .with_reflink_repair()
                .unwrap();
            db.scrub_step(Default::default(), None, None).unwrap();
        }
        panic!("missed reflink repair boundary {n}");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        let (dir, _) = setup(recovery);
        let root = dir.path();
        let mut db = seed_extents(root, 8, 8, CodePlacement::Cycle);
        stage(&db).install(&mut db).unwrap();
        let status = db.code_extents().unwrap();
        drop(db);
        let file = fs::read_dir(slot(root, 0))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let original = fs::read(&file).unwrap();
        let mut damaged = original.clone();
        damaged[0] ^= 1;
        *damaged.last_mut().unwrap() ^= 1;
        let capable = supports_clone(&file, &root.join("clone-probe"));
        let staged = file.with_file_name(format!(
            ".qoredb-repair-{}",
            file.file_name().unwrap().to_str().unwrap()
        ));
        for at in 1..=if capable { 6 } else { 3 } {
            fs::write(&file, &damaged).unwrap();
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(
                        module_path!(),
                        "::reflink_process_loss_never_exposes_a_partial_patch"
                    )
                    .split_once("::")
                    .unwrap()
                    .1,
                ])
                .env("QDB_REFLINK_ABORT", root)
                .env("QDB_REFLINK_POINT", at.to_string())
                .output()
                .unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let renamed = matches!(at, 2 | 3);
            assert_eq!(
                &fs::read(&file).unwrap(),
                if renamed { &original } else { &damaged }
            );
            assert_eq!(staged.exists(), at == 1);
            if at == 1 {
                assert_eq!(fs::read(&staged).unwrap(), original);
            }
            let report = recover(root, Default::default()).unwrap();
            assert_eq!(report.reflink, None);
            assert_eq!(
                report.members[0].written_bytes,
                if at >= 4 { original.len() as u64 } else { 0 }
            );
            assert_eq!(
                report.members[0].readback_bytes,
                if renamed { 0 } else { original.len() as u64 }
            );
            assert_eq!(fs::read(&file).unwrap(), original);
            assert!(!staged.exists());
            let db = open(root, TierReadMode::Frame).unwrap();
            assert_eq!(db.code_extents().unwrap(), status);
            assert_eq!(
                db.audit_page(db.pin(None).unwrap(), 0, Default::default())
                    .unwrap()
                    .transactions,
                10
            );
            assert_eq!(point(&db, 7).unwrap(), "original 7");
        }
    }
}
