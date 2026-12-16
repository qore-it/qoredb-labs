use super::*;
use crate::partition::ScrubCursor;

fn installed(root: &Path, read: TierReadMode, n: usize) -> Store {
    let mut db = open(root, read).unwrap();
    for _ in 0..n {
        transfer(&db).install(&mut db).unwrap();
    }
    db
}

fn exclude(root: &Path, group: usize, hide: bool) {
    for s in 2 * group..2 * group + 2 {
        let parked = root.join(format!("park-{s}"));
        if hide {
            fs::rename(slot(root, s), parked).unwrap();
        } else {
            fs::rename(parked, slot(root, s)).unwrap();
        }
    }
}

#[test]
fn changing_a_shard_during_verification_fences_the_binding_instead_of_healing_it() {
    for remove in [false, true] {
        let (dir, raw) = setup(RecoveryMode::Scan);
        let root = dir.path();
        let db = installed(root, TierReadMode::Frame, 1);
        let pool = db.tier.as_ref().unwrap().pool().unwrap();
        let file = &names(root, &raw)[0];
        let mut bill = CodeRepairReport::empty(db.tier().unwrap(), 0, None, None);
        let result = db.observe(|| {
            pool.scrub_shards(Locator::new(&raw), &mut bill, |body| {
                assert_eq!(body, raw);
                if remove {
                    fs::remove_file(file).unwrap();
                } else {
                    damage(file);
                }
                Ok(())
            })
        });
        assert!(matches!(
            result,
            Err(Error::Corrupt("tier object changed during verification"))
        ));
        assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
        assert!(bill.members.iter().all(|m| m.written_bytes == 0));
        drop(db);
        let db = open(root, TierReadMode::Frame).unwrap();
        let work = db.scrub_step(Default::default(), None, None).unwrap();
        let slot = Locator::new(&raw).code_slots()[0];
        assert_eq!(work.bill.members[slot].created, u64::from(remove));
        assert_eq!(work.bill.members[slot].repaired, u64::from(!remove));
    }
}

#[test]
fn every_ordered_two_group_outage_checks_the_complete_surviving_set_and_returns_once() {
    let (dir, raw) = setup(RecoveryMode::Scan);
    let root = dir.path();
    drop(installed(root, TierReadMode::Frame, 1));
    let files = names(root, &raw);
    let slots = Locator::new(&raw).code_slots();
    let h = raw.len().div_ceil(2) as u64;
    for (i, &target) in slots.iter().enumerate() {
        let saved = fs::read(&files[i]).unwrap();
        for w in (0..4).filter(|&w| w != target / 2) {
            exclude(root, w, true);
            fs::remove_file(&files[i]).unwrap();
            let db = open(root, TierReadMode::Frame).unwrap();
            let original = db.tier.as_ref().unwrap();
            let group = w as u8;
            assert_eq!(original.prepare_scrub().unwrap(), Some(group));
            assert!(original.returned_group(group).is_err());
            let first = db
                .scrub_step(ScrubCursor::default(), Some(group), None)
                .unwrap();
            assert_eq!(first.cursor.at.through, 2);
            assert_eq!((first.record_bytes, first.route_bytes), (188, 464));
            assert_eq!(first.bill.pair_checks, 1);
            assert_eq!(first.bill.pair_rejections, 0);
            for (s, m) in first.bill.members.iter().enumerate() {
                let mut expect = crate::PoolMemberWork::default();
                if slots.contains(&s) && s / 2 != w {
                    expect.checked = 1;
                    if s == target {
                        expect.missing = 1;
                        expect.created = 1;
                        expect.written_bytes = h;
                        expect.readback_bytes = h;
                    } else {
                        expect.read_bytes = h;
                    }
                }
                assert_eq!(*m, expect);
            }
            assert_eq!(fs::read(&files[i]).unwrap(), saved);
            let masked = db.tier_code().unwrap();
            exclude(root, w, false);
            let returned = original.returned_group(group).unwrap();
            let second = db
                .scrub_step(Default::default(), Some(group), Some(&returned))
                .unwrap();
            assert_eq!(second.cursor.fingerprint, first.cursor.fingerprint);
            let helper = slots.iter().copied().find(|s| s / 2 != w).unwrap();
            for (s, m) in second.bill.members.iter().enumerate() {
                let selected = slots.contains(&s) && (s / 2 == w || s == helper);
                assert_eq!(m.checked, u64::from(selected));
                assert_eq!(m.read_bytes, h * u64::from(selected));
                assert_eq!((m.written_bytes, m.readback_bytes), (0, 0));
            }
            assert_eq!(db.tier_code().unwrap(), masked);
        }
    }
}

#[test]
fn returning_damage_is_charged_and_repaired_not_silently_credited() {
    for role in 0..4 {
        let (dir, raw) = setup(RecoveryMode::AllocatorSnapshot);
        let root = dir.path();
        drop(installed(root, TierReadMode::Whole, 1));
        let file = &names(root, &raw)[role];
        let data = fs::read(file).unwrap();
        let target = Locator::new(&raw).code_slots()[role];
        let group = target / 2;
        damage(file);
        exclude(root, group, true);
        let db = open(root, TierReadMode::Auto).unwrap();
        let held = Some(group as u8);
        let pre = db.scrub_step(Default::default(), held, None).unwrap();
        assert_eq!(pre.bill.members[target], Default::default());
        exclude(root, group, false);
        let reattached = db
            .tier
            .as_ref()
            .unwrap()
            .returned_group(group as u8)
            .unwrap();
        let result = db
            .scrub_step(Default::default(), held, Some(&reattached))
            .unwrap();
        let m = result.bill.members[target];
        assert_eq!((m.checked, m.damaged, m.repaired), (1, 1, 1));
        assert_eq!(result.bill.pair_rejections, 2);
        assert_eq!(result.bill.pair_checks, 3);
        assert_eq!(m.written_bytes, data.len() as u64);
        assert_eq!(m.readback_bytes, m.written_bytes);
        assert_eq!(fs::read(file).unwrap(), data);
    }
}

#[test]
fn a_return_does_not_authorize_a_different_directory_or_a_link() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let root = dir.path();
    drop(installed(root, TierReadMode::Frame, 1));
    exclude(root, 3, true);
    let db = open(root, TierReadMode::Frame).unwrap();
    let tier = db.tier.as_ref().unwrap();
    assert_eq!(tier.prepare_scrub().unwrap(), Some(3));
    assert!(tier.returned_group(255).is_err());
    symlink(root.join("park-6"), slot(root, 6)).unwrap();
    assert!(tier.returned_group(3).is_err());
    fs::remove_file(slot(root, 6)).unwrap();
    exclude(root, 3, false);
    fs::rename(slot(root, 0), root.join("uprooted")).unwrap();
    fs::create_dir(slot(root, 0)).unwrap();
    assert!(tier.returned_group(3).is_err());
}

#[test]
fn an_older_sweep_does_not_chase_newly_published_history() {
    let (dir, _) = setup(RecoveryMode::Scan);
    let mut db = installed(dir.path(), TierReadMode::Frame, 2);
    let first = db.scrub_step(Default::default(), None, None).unwrap();
    assert_eq!((first.bill.external_ranges, first.route_bytes), (2, 232));
    db.commit(&row(6)).unwrap();
    Batch::prepare(&db, 2, 0)
        .unwrap()
        .unwrap()
        .install(&mut db)
        .unwrap();
    transfer(&db).install(&mut db).unwrap();
    let second = db.scrub_step(first.cursor, None, None).unwrap();
    assert_eq!(
        (second.bill.external_through, second.cursor.at.through),
        (4, 4)
    );
    assert_eq!(second.route_bytes, 232);
    let next = db.scrub_step(Default::default(), None, None).unwrap();
    assert_eq!(next.bill.external_through, 6);
    assert_eq!(next.cursor.fingerprint, first.cursor.fingerprint);
    let mid = db.scrub_step(next.cursor, None, None).unwrap();
    assert_eq!(mid.cursor.fingerprint, second.cursor.fingerprint);
    assert_eq!(mid.route_bytes, 0);
}

#[test]
fn after_each_atomic_repair_boundary_a_fresh_scrub_revalidates_all_shards() {
    if let Some(path) = std::env::var_os("QDB_SCRUB_ABORT") {
        let db = open(Path::new(&path), TierReadMode::Frame).unwrap();
        crate::tier::arm_mirror(std::env::var("QDB_SCRUB_AT").unwrap().parse().unwrap());
        db.scrub_step(Default::default(), None, None).unwrap();
        panic!("missed scrub fault");
    }
    for recovery in [RecoveryMode::Scan, RecoveryMode::AllocatorSnapshot] {
        for at in 1..=3 {
            let (dir, raw) = setup(recovery);
            let root = dir.path();
            let db = installed(root, TierReadMode::Frame, 1);
            let cut = db.pin(None).unwrap();
            drop(db);
            let [_, file, _, _] = names(root, &raw);
            let original = fs::read(&file).unwrap();
            fs::remove_file(&file).unwrap();
            let out = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    concat!(
                        module_path!(),
                        "::after_each_atomic_repair_boundary_a_fresh_scrub_revalidates_all_shards"
                    )
                    .split_once("::")
                    .unwrap()
                    .1,
                ])
                .env("QDB_SCRUB_ABORT", root)
                .env("QDB_SCRUB_AT", at.to_string())
                .output()
                .unwrap();
            assert_eq!(out.status.signal(), Some(6), "{out:?}");
            assert_eq!(file.exists(), at > 1);
            let db = open(root, TierReadMode::Frame).unwrap();
            db.tier.as_ref().unwrap().prepare_scrub().unwrap();
            let r = db.scrub_step(Default::default(), None, None).unwrap();
            let count =
                |f: fn(&crate::PoolMemberWork) -> u64| r.bill.members.iter().map(f).sum::<u64>();
            assert_eq!(count(|m| m.checked), 4);
            assert_eq!(count(|m| m.written_bytes), 0);
            assert_eq!(
                count(|m| m.readback_bytes),
                if at == 1 { r.bill.shard_bytes } else { 0 }
            );
            assert_eq!(fs::read(&file).unwrap(), original);
            assert_eq!(
                db.audit_page(cut, 0, Default::default())
                    .unwrap()
                    .transactions,
                5
            );
        }
    }
}
