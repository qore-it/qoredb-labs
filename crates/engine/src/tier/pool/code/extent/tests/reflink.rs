use super::*;
use crate::ReflinkWork;

struct Sample {
    root: tempfile::TempDir,
    tier: Tier,
    locs: Vec<Locator>,
    file: PathBuf,
    original: Vec<u8>,
}

impl Sample {
    fn new() -> Self {
        let (root, tier, _, _) = fixture();
        let bodies: Vec<_> = [4097, 8192, 16385, 32768, 511]
            .into_iter()
            .enumerate()
            .map(|(i, n)| vec![i as u8 + 11; n])
            .collect();
        let mut locs: Vec<_> = bodies
            .iter()
            .map(|b| {
                let mut loc = Locator::new(b);
                loc.route = Some((CodePlacement::Online, 0));
                loc
            })
            .collect();
        extent_layout(AFTER, &mut locs).unwrap();
        tier.pool().unwrap().stage_extent(&locs, &bodies).unwrap();
        let file = path(root.path(), 0, &locs[0].code_name());
        let original = expected(root.path(), 0, &locs, &bodies).unwrap();
        Self {
            root,
            tier,
            locs,
            file,
            original,
        }
    }

    fn damage(&self, bad: &[usize]) -> Vec<u8> {
        let mut data = self.original.clone();
        for &piece in bad {
            let end: usize = self.locs[..=piece]
                .iter()
                .map(|l| l.len().div_ceil(2))
                .sum();
            data[end - 1] ^= 0xff;
        }
        fs::write(&self.file, &data).unwrap();
        data
    }

    fn repair(&self, group: Option<u8>) -> Result<CodeRepairReport> {
        let mut charges = bill(group, group.map(|_| 3));
        charges.reflink = Some(ReflinkWork::default());
        self.tier
            .pool()
            .unwrap()
            .repair_extent(&self.locs, &mut charges, |_, _| Ok(()))?;
        assert_eq!(fs::read(&self.file).unwrap(), self.original);
        assert_eq!(extent_files(self.root.path()), 4);
        Ok(charges)
    }
}

#[test]
fn reflink_distinguishes_patched_payload_from_full_readback_and_immutable_source() {
    let s = Sample::new();
    let length = s.original.len() as u64;
    for group in [None, Some(0)] {
        let damaged = s.damage(&[0, 2, 4]);
        let mut old = File::open(&s.file).unwrap();
        let report = s.repair(group).unwrap();
        let mut held = Vec::new();
        old.read_to_end(&mut held).unwrap();
        assert_eq!(held, damaged);
        assert_ne!(
            old.metadata().unwrap().ino(),
            fs::metadata(&s.file).unwrap().ino()
        );
        let member = report.members[0];
        assert_eq!((member.checked, member.repaired, member.damaged), (5, 1, 3));
        assert_eq!((member.read_bytes, member.readback_bytes), (length, length));
        let work = report.reflink.unwrap();
        let expected = if work.fallback_files != 0 {
            ReflinkWork {
                fallback_files: 1,
                fallback_bytes: length,
                ..Default::default()
            }
        } else {
            ReflinkWork {
                cloned_files: 1,
                cloned_bytes: length,
                patched_pieces: 3,
                patched_bytes: 2049 + 8193 + 256,
                ..Default::default()
            }
        };
        assert_eq!(work, expected);
        assert_eq!(
            member.written_bytes,
            expected.patched_bytes + expected.fallback_bytes
        );
        let repeat = s.repair(group).unwrap();
        assert_eq!(repeat.reflink, Some(ReflinkWork::default()));
        assert_eq!(
            sum(&repeat.members, |m| m.written_bytes + m.readback_bytes),
            0
        );
    }
}

#[test]
fn reflink_is_not_attempted_if_nothing_can_be_shared() {
    let s = Sample::new();
    let length = s.original.len() as u64;
    for size in [
        None,
        Some(15),
        Some(s.original.len()),
        Some(s.original.len() + 1),
    ] {
        match size {
            None => fs::remove_file(&s.file).unwrap(),
            Some(n) if n == s.original.len() => {
                s.damage(&[0, 1, 2, 3, 4]);
            }
            Some(n) => fs::write(&s.file, vec![0; n]).unwrap(),
        }
        repair::CLONE_ERROR.set(Some(Errno::IO));
        let report = s.repair(None).unwrap();
        assert_eq!(repair::CLONE_ERROR.take(), Some(Errno::IO));
        let member = report.members[0];
        assert_eq!(member.created, u64::from(size.is_none()));
        assert_eq!(member.repaired, u64::from(size.is_some()));
        assert_eq!(
            (member.readback_bytes, member.written_bytes),
            (length, length)
        );
        assert_eq!(report.reflink, Some(ReflinkWork::default()));
    }
}

#[test]
fn reflink_never_copies_unexamined_helper_bytes_on_return() {
    let s = Sample::new();
    let helper = path(s.root.path(), 2, &s.locs[0].code_name());
    let original = fs::read(&helper).unwrap();
    let mut damaged = original.clone();
    // Group 1 is the first helper for range 1, but isn't read for range 0.
    assert_eq!(s.locs[0].code_slots()[0], 4);
    assert_eq!(s.locs[1].code_slots()[0], 2);
    damaged[0] ^= 1;
    damaged[s.locs[0].len().div_ceil(2)] ^= 1;
    fs::write(&helper, &damaged).unwrap();
    let pool = s.tier.pool().unwrap();
    for live in [false, true] {
        let mut charges = bill(Some(0), None);
        charges.reflink = Some(ReflinkWork::default());
        repair::CLONE_ERROR.set(Some(Errno::IO));
        pool.renew_extent(&s.locs, &mut charges, live, |_, _| Ok(()))
            .unwrap();
        assert_eq!(repair::CLONE_ERROR.take(), Some(Errno::IO));
        let work = charges.members[2];
        assert_eq!((work.checked, work.damaged), (2, 1));
        assert_eq!(charges.reflink, Some(ReflinkWork::default()));
        if live {
            assert_eq!(work.written_bytes, original.len() as u64);
            assert_eq!(fs::read(&helper).unwrap(), original);
        } else {
            assert_eq!(work.written_bytes, 0);
            assert_eq!(fs::read(&helper).unwrap(), damaged);
        }
    }
}

#[test]
fn reflink_only_falls_back_for_unsupported_operations() {
    let s = Sample::new();
    for error in [Errno::IO, Errno::NOSPC, Errno::PERM, Errno::INVAL] {
        let damaged = s.damage(&[1]);
        repair::CLONE_ERROR.set(Some(error));
        assert!(matches!(s.repair(None), Err(Error::Storage(_))));
        assert_eq!(fs::read(&s.file).unwrap(), damaged);
        assert_eq!(fs::read_dir(s.file.parent().unwrap()).unwrap().count(), 1);
    }
    for error in [Errno::NOTTY, Errno::OPNOTSUPP] {
        s.damage(&[2]);
        repair::CLONE_ERROR.set(Some(error));
        let report = s.repair(None).unwrap();
        let length = s.original.len() as u64;
        assert_eq!(
            report.reflink.unwrap(),
            ReflinkWork {
                fallback_files: 1,
                fallback_bytes: length,
                ..Default::default()
            }
        );
        assert_eq!(report.members[0].written_bytes, length);
        assert_eq!(report.members[0].readback_bytes, length);
    }
}

#[test]
fn reflink_rechecks_staging_and_does_not_charge_writes_twice() {
    let s = Sample::new();
    let staged = s
        .file
        .with_file_name(format!(".qoredb-repair-{}", s.locs[0].code_name()));
    let mut wrong = s.original.clone();
    wrong[0] ^= 1;
    let damaged = s.damage(&[4]);
    fs::write(&staged, wrong).unwrap();
    assert!(matches!(s.repair(None), Err(Error::Corrupt(_))));
    assert_eq!(fs::read(&s.file).unwrap(), damaged);
    fs::write(&staged, &s.original).unwrap();
    let report = s.repair(None).unwrap();
    assert!(!staged.exists());
    assert_eq!(report.members[0].written_bytes, 0);
    assert_eq!(report.members[0].readback_bytes, s.original.len() as u64);
    assert_eq!(report.reflink, Some(ReflinkWork::default()));
}

#[test]
fn reflink_refuses_a_changed_source_or_a_failed_final_range() {
    let s = Sample::new();
    for replace in [true, false] {
        let damaged = s.damage(&[1]);
        let mut charges = bill(None, None);
        charges.reflink = Some(ReflinkWork::default());
        let result = s
            .tier
            .pool()
            .unwrap()
            .repair_extent(&s.locs, &mut charges, |i, _| {
                if i == s.locs.len() - 1 {
                    if !replace {
                        return Err(Error::Corrupt("last range rejected"));
                    }
                    fs::remove_file(&s.file).unwrap();
                    fs::write(&s.file, &damaged).unwrap();
                }
                Ok(())
            });
        assert!(matches!(result, Err(Error::Corrupt(_))));
        assert_eq!(fs::read(&s.file).unwrap(), damaged);
        assert_eq!(sum(&charges.members, |m| m.written_bytes), 0);
        assert_eq!(charges.reflink, Some(ReflinkWork::default()));
    }
}
