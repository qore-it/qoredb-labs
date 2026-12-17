use super::*;
use crate::CellPolicy;
use std::time::Duration;

fn attach(root: &Path, token: &str, n: usize) -> Result<DomainStore> {
    DomainStore::open_cells(&root.join("db"), &root.join("cells"), token, n)
}

fn layout(mode: RecoveryMode, n: usize) -> (tempfile::TempDir, String) {
    let dir = setup_domain(mode, 4);
    let root = dir.path();
    let token = enroll(root, 4);
    let source = indexed(root, 4, &token).unwrap();
    let dest = root.join("cells");
    let bill = source.split_cells(&dest, n).unwrap();
    assert_eq!(bill.source_bytes, source.layout().coded_bytes);
    assert_eq!(bill.source_bytes, bill.written_bytes);
    assert_eq!(bill.written_bytes, bill.readback_bytes);
    assert_eq!(bill.files, n as u64 * source.layout().files);
    assert!(source.split_cells(&dest, n).is_err());
    (dir, token)
}

pub(super) fn lane(root: &Path, slot: usize, n: usize) -> PathBuf {
    root.join(format!("cells/slot-{slot}/lane-{n}"))
}

pub(super) fn toggle(root: &Path, group: usize, back: bool) {
    for slot in group * 2..group * 2 + 2 {
        let src = root.join(format!("cells/slot-{slot}"));
        let dst = root.join(format!("absent-{slot}"));
        if back {
            fs::rename(dst, src).unwrap();
        } else {
            fs::rename(src, dst).unwrap();
        }
    }
}

pub(super) fn lose(root: &Path, target: usize, mask: u16, n: usize) -> Vec<(PathBuf, Vec<u8>)> {
    let mut gone = Vec::new();
    for slot in target * 2..target * 2 + 2 {
        for i in 0..n {
            if mask & (1 << i) == 0 {
                continue;
            }
            for f in fs::read_dir(lane(root, slot, i)).unwrap() {
                let path = f.unwrap().path();
                gone.push((path.clone(), fs::read(&path).unwrap()));
                fs::remove_file(&path).unwrap();
            }
        }
    }
    gone
}

#[test]
fn all_slot_phase_shifts_and_group_roles_restore_only_the_missing_symbols() {
    for n in [1, 4, 8] {
        let (dir, token) = layout(RecoveryMode::Scan, n);
        let root = dir.path();
        let plain = indexed(root, 4, &token).unwrap();
        let before = plain.io();
        for i in 1..=18 {
            point(plain.reader(), i).unwrap();
        }
        let expected = plain.io().since(before);
        drop(plain);
        let db = attach(root, &token, n).unwrap();
        let initial = db.cell_io().unwrap();
        for i in 1..=18 {
            assert_eq!(point(db.reader(), i).unwrap(), format!("original {i}"));
        }
        let io = db.cell_io().unwrap().since(initial);
        assert_eq!(io.read_bytes, expected.read_bytes);
        assert_eq!(io.reads, n as u64 * expected.reads);
        assert!(db.repairer().repair(0, 1, 0, 4096).is_err());
        assert!(db.repairer().resume(0, 1, 10).is_err());
        drop(db);
        for target in 0..4 {
            for held in (0..4).filter(|&i| i != target) {
                toggle(root, held, false);
                let mask = match held {
                    0 => 1,
                    1 => (1 << n) - 1,
                    _ => 1 | (1 << (n - 1)),
                };
                let lost = lose(root, target, mask, n);
                let bytes = lost.iter().map(|v| v.1.len() as u64).sum::<u64>();
                let db = attach(root, &token, n).unwrap();
                assert_eq!(db.missing(), 1 << held);
                assert_eq!(point(db.reader(), 15).unwrap(), "original 15");
                let r = db
                    .repairer()
                    .recover_cells(target, Default::default())
                    .unwrap();
                let b = r.work;
                assert_eq!(
                    (b.extents, b.ranges, b.through, b.complete),
                    (2, 16, 18, true)
                );
                assert_eq!(b.donor_bytes, 2 * bytes);
                assert_eq!(b.links.iter().flatten().sum::<u64>(), 2 * bytes);
                assert_eq!((b.written_bytes, b.readback_bytes), (bytes, bytes));
                assert_eq!(b.target_read_bytes + bytes, db.layout().group_bytes);
                assert_eq!(b.created, lost.len() as u64);
                for (path, original) in lost {
                    assert_eq!(fs::read(path).unwrap(), original);
                }
                drop(db);
                toggle(root, held, true);
                let db = attach(root, &token, n).unwrap();
                let back = db.repairer().check_group(held, 0, 4096).unwrap();
                assert_eq!(back.written_bytes, 0);
                assert_eq!(back.target_read_bytes, db.layout().group_bytes);
            }
        }
    }
}

#[test]
fn watch_discovers_later_missing_and_changed_parts_and_preserves_hot_retries() {
    let (dir, token) = layout(RecoveryMode::AllocatorSnapshot, 4);
    let root = dir.path();
    toggle(root, 0, false);
    let mut db = attach(root, &token, 4).unwrap();
    let cut = db.reader().pin(None).unwrap();
    let p = CellPolicy {
        idle_bps: 4_000_000,
        busy_bps: 1_000_000,
        ..Default::default()
    };
    let watch = db.maintain_cells(p, Duration::from_millis(500)).unwrap();
    assert!(db.maintain_cells(p, Duration::from_millis(1)).is_err());
    let first = watch
        .wait_after(0, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert!(first.groups.iter().all(|r| r.work.written_bytes == 0));
    let lost = lose(root, 2, 1, 4);
    let altered = fs::read_dir(lane(root, 4, 2))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let bytes = fs::read(&altered).unwrap();
    damage(&altered);
    let ack = db.commit(&row(19)).unwrap();
    assert_eq!(point(db.reader(), 17).unwrap(), "original 17");
    let pass = watch
        .wait_after(first.pass, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    watch.stop().unwrap();
    assert_eq!(pass.unavailable, 1);
    assert_eq!(pass.groups.len(), 3);
    let work = &pass.groups[1].work;
    assert_eq!(work.target, 2);
    assert_eq!(work.created, lost.len() as u64);
    assert_eq!(work.repaired, 1);
    assert_eq!(fs::read(altered).unwrap(), bytes);
    for (path, original) in lost {
        assert_eq!(fs::read(path).unwrap(), original);
    }
    assert_eq!(
        db.reader()
            .audit_page(cut, 0, Default::default())
            .unwrap()
            .transactions,
        18
    );
    drop(db);
    let mut db = attach(root, &token, 4).unwrap();
    assert_eq!(db.commit(&row(19)).unwrap(), ack);
    assert_eq!(
        db.repairer().recover_cells(2, p).unwrap().work.donor_bytes,
        0
    );
}

#[test]
fn neither_a_bad_donor_nor_a_forged_commitment_can_publish_a_repair() {
    for bad_record in [false, true] {
        let (dir, token) = layout(RecoveryMode::Scan, 4);
        let root = dir.path();
        toggle(root, 0, false);
        let lost = lose(root, 3, 15, 4);
        if bad_record {
            damage_record(root, 2, 12);
        }
        let db = attach(root, &token, 4).unwrap();
        if !bad_record {
            for slot in [2, 3] {
                for f in fs::read_dir(lane(root, slot, 0)).unwrap() {
                    damage(&f.unwrap().path());
                }
            }
        }
        assert!(matches!(
            db.repairer().recover_cells(3, Default::default()),
            Err(Error::Corrupt(_))
        ));
        assert!(lost.iter().all(|(path, _)| !path.exists()));
        assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn mount_generation_shape_and_coverage_are_not_optional() {
    let (dir, token) = layout(RecoveryMode::Scan, 4);
    let root = dir.path();
    for n in [0, 1, 2, 5, 8, 16] {
        assert!(attach(root, &token, n).is_err());
    }
    assert!(DomainStore::open_indexed(&root.join("db"), &root.join("cells"), 4, &token).is_err());
    let db = attach(root, &token, 4).unwrap();
    let path = lane(root, 1, 1);
    let away = root.join("moved");
    fs::rename(&path, &away).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(db.repairer().recover_cells(0, Default::default()).is_err());
    assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    drop(db);
    fs::remove_dir(&path).unwrap();
    symlink(&away, &path).unwrap();
    assert!(attach(root, &token, 4).is_err());
    fs::remove_file(&path).unwrap();
    fs::rename(away, path).unwrap();
    DomainStore::revoke(&root.join("db"), &token).unwrap();
    let second = enroll(root, 4);
    assert!(attach(root, &token, 4).is_err());
    assert!(attach(root, &second, 4).is_err());
}

#[test]
fn first_extent_metadata_only_schedules_work_and_hints_never_acknowledge_it() {
    let (dir, token) = layout(RecoveryMode::AllocatorSnapshot, 8);
    let root = dir.path();
    toggle(root, 0, false);
    let lost = lose(root, 3, 0b10000001, 8);
    let db = attach(root, &token, 8).unwrap();
    let before = db.cell_io().unwrap();
    let r = db.repairer();
    let survey = r.survey_cells(0).unwrap();
    assert_eq!(survey.priority, 8);
    assert_eq!(survey.missing, [0, 0, 0, 129]);
    assert_eq!(survey.sampled, [0, 255, 255, 255]);
    assert_eq!(survey.verified_ranges, 0);
    assert_eq!(db.cell_io().unwrap(), before);
    assert!(r.survey_cells(1).is_err());
    assert!(r.survey_cells(16).is_err());
    let hint = survey.priority;
    let part = r
        .recover_cells(
            3,
            CellPolicy {
                extents: 1,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!part.work.complete);
    drop(r);
    drop(db);
    let db = attach(root, &token, 8).unwrap();
    assert_eq!(db.repairer().survey_cells(0).unwrap().priority, 0);
    let worker = db
        .maintain_priority_cells(Default::default(), Duration::from_secs(5), hint)
        .unwrap();
    let priority = worker
        .wait_priority_after(0, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert_eq!(priority.pending, 0b0110);
    assert_eq!(priority.groups.len(), 1);
    let work = &priority.groups[0].work;
    assert_eq!((work.target, work.ranges, work.complete), (3, 16, true));
    assert_eq!(
        work.target_read_bytes + work.readback_bytes,
        db.layout().group_bytes
    );
    assert_eq!(work.created + part.work.created, lost.len() as u64);
    let full = worker
        .wait_after(0, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    worker.stop().unwrap();
    assert_eq!(
        full.groups
            .iter()
            .map(|v| v.work.target)
            .collect::<Vec<_>>(),
        [3, 1, 2]
    );
    assert_eq!(full.pending, 0);
    assert_eq!(full.unavailable, 1);
    for (path, bytes) in lost {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn silent_damage_is_healed_after_an_empty_priority_result() {
    let (dir, token) = layout(RecoveryMode::Scan, 4);
    let root = dir.path();
    let db = attach(root, &token, 4).unwrap();
    let path = fs::read_dir(lane(root, 6, 1))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let original = fs::read(&path).unwrap();
    damage(&path);
    let worker = db
        .maintain_priority_cells(Default::default(), Duration::from_secs(10), 0)
        .unwrap();
    let early = worker
        .wait_priority_after(0, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert!(early.groups.is_empty());
    assert_eq!(early.pending, 15);
    assert_eq!(early.survey.as_ref().unwrap().verified_ranges, 0);
    let all = worker
        .wait_after(0, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    worker.stop().unwrap();
    assert_eq!(db.directory_io().unwrap().witness_reads, 9);
    assert_eq!(all.groups[3].work.repaired, 1);
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(all.pending, 0);
}

#[test]
fn a_wrong_hint_does_not_suppress_detection_and_truncation_is_not_absence() {
    let (dir, token) = layout(RecoveryMode::Scan, 4);
    let root = dir.path();
    let db = attach(root, &token, 4).unwrap();
    for f in fs::read_dir(lane(root, 3, 0)).unwrap() {
        fs::write(f.unwrap().path(), []).unwrap();
    }
    let survey = db.repairer().survey_cells(8).unwrap();
    assert_eq!(survey.wrong_length, [0, 1, 0, 0]);
    assert_eq!(survey.missing, [0; 4]);
    assert_eq!(survey.priority, 10);
    let watch = db
        .maintain_priority_cells(Default::default(), Duration::from_secs(10), 8)
        .unwrap();
    let urgent = watch
        .wait_priority_after(0, Duration::from_secs(10))
        .unwrap()
        .unwrap();
    watch.stop().unwrap();
    assert_eq!(urgent.groups[0].work.repaired, 2);
    assert_eq!(urgent.groups[1].work.created, 0);
    assert_eq!(urgent.pending, 5);
}

#[test]
fn restart_rechecks_each_lane_after_any_interrupted_publication() {
    if let Some(dir) = std::env::var_os("QDB_CELL_CRASH") {
        let token = std::env::var("QDB_CELL_TOKEN").unwrap();
        let db = attach(Path::new(&dir), &token, 4).unwrap();
        crate::tier::arm_mirror(std::env::var("QDB_CELL_STEP").unwrap().parse().unwrap());
        db.repairer().recover_cells(3, Default::default()).unwrap();
        panic!("missed cell crash");
    }
    for mode in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for step in 1..=3 {
            let (dir, token) = layout(mode, 4);
            let root = dir.path();
            toggle(root, 2, false);
            let lost = lose(root, 3, 5, 4);
            let name = concat!(
                module_path!(),
                "::restart_rechecks_each_lane_after_any_interrupted_publication"
            );
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name.split_once("::").unwrap().1])
                .env("QDB_CELL_CRASH", root)
                .env("QDB_CELL_TOKEN", &token)
                .env("QDB_CELL_STEP", step.to_string())
                .output()
                .unwrap();
            assert_eq!(child.status.signal(), Some(6), "{child:?}");
            let db = attach(root, &token, 4).unwrap();
            let bill = db
                .repairer()
                .recover_cells(3, Default::default())
                .unwrap()
                .work;
            assert!(bill.complete);
            assert_eq!(
                bill.target_read_bytes + bill.readback_bytes,
                db.layout().group_bytes
            );
            for (path, bytes) in lost {
                assert_eq!(fs::read(path).unwrap(), bytes);
            }
        }
    }
}
