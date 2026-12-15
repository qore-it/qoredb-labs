use super::*;

fn target(group: u8, withhold: Option<u8>) -> CodeRepairOptions<'static> {
    CodeRepairOptions {
        group: Some(group),
        withhold,
        ranges: 1,
        ..Default::default()
    }
}

fn place(root: &Path) {
    let mut db = open(root, TierReadMode::Frame).unwrap();
    transfer(&db).install(&mut db).unwrap();
}

#[test]
fn all_ordered_group_losses_charge_two_donors_one_target_and_no_withheld_bytes() {
    let (dir, raw) = setup(RecoveryMode::Scan);
    let root = dir.path();
    place(root);
    let loc = Locator::new(&raw);
    let files = names(root, &raw);
    let size = raw.len().div_ceil(2) as u64;
    for (role, slot_id) in loc.code_slots().into_iter().enumerate() {
        let group = slot_id as u8 / 2;
        let bytes = fs::read(&files[role]).unwrap();
        for withheld in (0u8..4).filter(|g| *g != group) {
            let absent = usize::from(withheld) * 2;
            for i in absent..absent + 2 {
                fs::rename(slot(root, i), root.join(format!("lost-{i}"))).unwrap();
            }
            fs::remove_file(&files[role]).unwrap();
            assert!(recover(root, target(group, None)).is_err());
            let request = target(group, Some(withheld));
            let page = recover(root, request).unwrap();
            assert_eq!(
                (
                    page.scanned_ranges,
                    page.shard_bytes,
                    page.pair_checks,
                    page.pair_rejections
                ),
                (1, size, 1, 0)
            );
            for (i, s) in page.members.iter().enumerate() {
                if i == slot_id {
                    assert_eq!(
                        (
                            s.checked,
                            s.missing,
                            s.created,
                            s.written_bytes,
                            s.readback_bytes,
                            s.read_bytes
                        ),
                        (1, 1, 1, size, size, 0)
                    );
                } else if loc.code_slots().contains(&i) && i / 2 != usize::from(withheld) {
                    assert_eq!(
                        (s.checked, s.read_bytes, s.written_bytes, s.readback_bytes),
                        (1, size, 0, 0)
                    );
                } else {
                    assert_eq!(*s, Default::default());
                }
            }
            assert_eq!(fs::read(&files[role]).unwrap(), bytes);
            let marks = files[role].metadata().unwrap().ino();
            let clean = recover(root, request).unwrap();
            assert_eq!(
                clean.members.iter().map(|c| c.read_bytes).sum::<u64>(),
                2 * size
            );
            assert_eq!(clean.members[slot_id].read_bytes, size);
            assert!(
                clean
                    .members
                    .iter()
                    .all(|c| c.written_bytes == 0 && c.readback_bytes == 0)
            );
            assert_eq!(files[role].metadata().unwrap().ino(), marks);
            for i in absent..absent + 2 {
                fs::rename(root.join(format!("lost-{i}")), slot(root, i)).unwrap();
            }
        }
    }
}

#[test]
fn a_charged_bad_donor_is_not_rewritten_by_selective_repair() {
    let (dir, raw) = setup(RecoveryMode::Scan);
    let root = dir.path();
    place(root);
    let [a, b, c, d] = names(root, &raw);
    let slots = Locator::new(&raw).code_slots();
    let original = fs::read(&a).unwrap();
    let size = original.len() as u64;
    damage(&b);
    let bad = fs::read(&b).unwrap();
    fs::remove_file(&a).unwrap();
    let group = slots[0] as u8 / 2;
    assert!(recover(root, target(group, Some(slots[3] as u8 / 2))).is_err());
    assert!(!a.exists());
    let bill = recover(root, target(group, None)).unwrap();
    assert_eq!((bill.pair_checks, bill.pair_rejections), (3, 2));
    assert_eq!(
        bill.members.iter().map(|s| s.read_bytes).sum::<u64>(),
        3 * size
    );
    let s = bill.members[slots[1]];
    assert_eq!(
        (
            s.checked,
            s.damaged,
            s.repaired,
            s.read_bytes,
            s.written_bytes
        ),
        (1, 1, 0, size, 0)
    );
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(fs::read(&b).unwrap(), bad);
    fs::remove_file(c).unwrap();
    let scrub = recover(root, Default::default()).unwrap();
    assert_eq!(scrub.members[slots[1]].repaired, 1);
    assert_eq!(scrub.members[slots[2]].created, 1);
    assert!(d.exists());
    assert_eq!(
        point(&open(root, TierReadMode::Auto).unwrap(), 2).unwrap(),
        "original 2"
    );
    assert!(
        recover(root, Default::default())
            .unwrap()
            .members
            .iter()
            .all(|s| s.read_bytes == 0 || s.read_bytes == size)
    );
}

#[test]
fn legacy_seed_checks_source_and_restores_only_the_requested_page() {
    let (dir, raw) = setup(RecoveryMode::AllocatorSnapshot);
    let root = dir.path();
    let legacy = root.join("tier");
    let mut db = Store::open_bound(root.join("db"), Default::default(), Some(&legacy)).unwrap();
    for _ in 0..2 {
        transfer(&db).install(&mut db).unwrap();
    }
    let info = db.info().unwrap();
    drop(db);
    let request = CodeRepairOptions {
        source_dir: Some(&legacy),
        ranges: 1,
        ..Default::default()
    };
    for bad in [
        CodeRepairOptions {
            after: 1,
            ..request
        },
        CodeRepairOptions {
            after: 5,
            ..request
        },
        CodeRepairOptions {
            ranges: 257,
            ..request
        },
        CodeRepairOptions {
            ranges: 0,
            ..request
        },
        CodeRepairOptions {
            group: Some(1),
            ..request
        },
        CodeRepairOptions {
            withhold: Some(3),
            ..request
        },
        target(4, None),
        target(1, Some(1)),
        target(2, Some(4)),
        CodeRepairOptions {
            source_dir: Some(&root.join("code")),
            ..request
        },
    ] {
        assert!(recover(root, bad).is_err());
    }
    let page = recover(root, request).unwrap();
    assert_eq!(
        (
            page.next,
            page.through,
            page.scanned_ranges,
            page.pair_checks
        ),
        (Some(2), 2, 1, 0)
    );
    assert_eq!(page.source_read_bytes, raw.len() as u64);
    assert_eq!(page.members.iter().map(|m| m.created).sum::<u64>(), 4);
    assert_eq!(
        page.members.iter().map(|m| m.written_bytes).sum::<u64>(),
        4 * page.shard_bytes
    );
    assert!(open(root, TierReadMode::Frame).is_err());
    let next = recover(
        root,
        CodeRepairOptions {
            after: 2,
            ..request
        },
    )
    .unwrap();
    assert_eq!((next.through, next.next), (4, None));
    assert_eq!(
        next.source_read_bytes + page.source_read_bytes,
        page.external_bytes
    );
    assert_eq!(
        recover(
            root,
            CodeRepairOptions {
                after: 4,
                ..request
            }
        )
        .unwrap()
        .scanned_ranges,
        0
    );
    let bad = fs::read_dir(&legacy)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| fs::read(p).unwrap() == raw)
        .unwrap();
    damage(&bad);
    assert!(recover(root, request).is_err());
    let mut coded = open(root, TierReadMode::Frame).unwrap();
    assert_eq!(coded.info().unwrap(), info);
    for i in 1..=5 {
        assert_eq!(coded.commit(&row(i)).unwrap().sequence, i);
    }
}

#[test]
fn a_repair_stage_is_not_an_authority_after_interruption() {
    if let Some(path) = std::env::var_os("QDB_RECODE_CRASH") {
        crate::tier::arm_mirror(std::env::var("QDB_RECODE_STEP").unwrap().parse().unwrap());
        recover(Path::new(&path), Default::default()).unwrap();
        panic!("missed coded repair interruption");
    }
    for step in 1..=3 {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        place(root);
        let [a, b, c, _] = names(root, &raw);
        let original = fs::read(&a).unwrap();
        fs::remove_file(&a).unwrap();
        let child=Command::new(std::env::current_exe().unwrap()).args(["--exact",
            "partition::external::tests::code::repair::a_repair_stage_is_not_an_authority_after_interruption"])
            .env("QDB_RECODE_CRASH",root).env("QDB_RECODE_STEP",step.to_string()).output().unwrap();
        assert_eq!(child.status.signal(), Some(6), "{child:?}");
        assert_eq!(a.exists(), step > 1);
        if step == 1 {
            let backup = fs::read(&b).unwrap();
            fs::remove_file(&b).unwrap();
            fs::remove_file(&c).unwrap();
            assert!(recover(root, Default::default()).is_err());
            assert!(!a.exists());
            fs::write(&b, backup).unwrap();
        }
        let page = recover(root, Default::default()).unwrap();
        let report = page.members[Locator::new(&raw).code_slots()[0]];
        assert_eq!(report.written_bytes, 0);
        assert_eq!(report.created, u64::from(step == 1));
        assert_eq!(fs::read(&a).unwrap(), original);
        assert_eq!(
            point(&open(root, TierReadMode::Frame).unwrap(), 1).unwrap(),
            "original 1"
        );
    }
}
