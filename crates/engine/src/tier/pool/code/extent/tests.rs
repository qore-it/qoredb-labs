use super::*;
use crate::{CodeRepairReport, StoreId};

mod reflink;

const AFTER: u64 = 11;

fn fixture() -> (tempfile::TempDir, Tier, Vec<Locator>, Vec<Vec<u8>>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for slot in 0..SLOTS {
        fs::create_dir_all(root.join("code").join(format!("slot-{slot}"))).unwrap();
    }
    fs::create_dir_all(root.join("store")).unwrap();
    let tier = Source::Code(&root.join("code"))
        .attach(&root.join("store"))
        .unwrap();
    let bodies = vec![
        (0..=41u8).collect::<Vec<u8>>(),
        b"one immutable extent per slot".to_vec(),
        (0..=250u8).rev().collect::<Vec<u8>>(),
    ];
    let mut locs: Vec<Locator> = bodies.iter().map(|body| Locator::new(body)).collect();
    extent_layout(AFTER, &mut locs).unwrap();
    (dir, tier, locs, bodies)
}

fn bill(group: Option<u8>, withhold: Option<u8>) -> CodeRepairReport {
    CodeRepairReport {
        store_id: StoreId([0; 16]),
        head: 0,
        external_through: 0,
        external_ranges: 0,
        external_bytes: 0,
        after: AFTER,
        through: AFTER,
        next: None,
        group,
        withhold,
        scanned_ranges: 0,
        shard_bytes: 0,
        source_read_bytes: 0,
        pair_checks: 0,
        pair_rejections: 0,
        members: Default::default(),
        reflink: None,
    }
}

fn path(root: &Path, slot: usize, name: &str) -> PathBuf {
    root.join("code").join(format!("slot-{slot}")).join(name)
}

fn halves(locs: &[Locator]) -> u64 {
    locs.iter().map(|loc| loc.len().div_ceil(2) as u64).sum()
}

fn pieces_in(locs: &[Locator], slot: usize) -> u64 {
    locs.iter()
        .filter(|loc| loc.code_slots().contains(&slot))
        .count() as u64
}

fn sum<T>(members: &[T; SLOTS], mut field: impl FnMut(&T) -> u64) -> u64 {
    members.iter().map(&mut field).sum()
}

fn extent_files(root: &Path) -> usize {
    let mut found = 0;
    for slot in 0..SLOTS {
        for entry in fs::read_dir(path(root, slot, "")).unwrap() {
            if entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".qex")
            {
                found += 1;
            }
        }
    }
    found
}

/// The exact file this slot must hold, from the pieces the code defines.
fn expected(root: &Path, slot: usize, locs: &[Locator], bodies: &[Vec<u8>]) -> Option<Vec<u8>> {
    let name = locs[0].code_name();
    let mut bytes = Vec::new();
    for (loc, body) in locs.iter().zip(bodies) {
        let slots = loc.code_slots();
        if let Some(role) = (0..4).find(|&role| slots[role] == slot) {
            bytes.extend_from_slice(&math::encode(role, body));
        }
    }
    if bytes.is_empty() {
        return None;
    }
    let len = fs::metadata(path(root, slot, &name)).unwrap().len();
    assert_eq!(bytes.len() as u64, len, "slot {slot} file length");
    Some(bytes)
}

fn intact(root: &Path, slot: usize, locs: &[Locator], bodies: &[Vec<u8>]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for (loc, body) in locs.iter().zip(bodies) {
        let slots = loc.code_slots();
        if let Some(role) = (0..4).find(|&role| slots[role] == slot) {
            bytes.extend_from_slice(&math::encode(role, body));
        }
    }
    (!bytes.is_empty())
        .then_some(bytes)
        .filter(|bytes| fs::read(path(root, slot, &locs[0].code_name())).unwrap() == *bytes)
}

#[test]
fn every_slot_file_is_the_exact_concatenation_of_its_half_shards() {
    let (dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    let stage = pool.stage_extent(&locs, &bodies).unwrap();
    assert!(stage.created);
    pool.confirm_extent(&stage).unwrap();
    let name = locs[0].code_name();
    assert!(name.ends_with(".qex"), "extent file name is {name}");
    let mut written = 0;
    let mut files = 0;
    for slot in 0..SLOTS {
        let Some(bytes) = expected(dir.path(), slot, &locs, &bodies) else {
            assert!(
                !path(dir.path(), slot, &name).exists(),
                "slot {slot} is unused"
            );
            continue;
        };
        files += 1;
        written += bytes.len() as u64;
        assert_eq!(fs::read(path(dir.path(), slot, &name)).unwrap(), bytes);
    }
    assert_eq!(files, locs[0].extent.unwrap().files);
    assert_eq!(files, extent_files(dir.path()));
    let counts = *pool.code_counts();
    assert_eq!((counts.created, counts.reused), (files as u64, 0));
    assert_eq!(counts.written_bytes, written);
    assert_eq!(counts.readback_bytes, written);
    assert!(!pool.stage_extent(&locs, &bodies).unwrap().created);
    let counts = *pool.code_counts();
    assert_eq!(
        (counts.created, counts.reused),
        (files as u64, files as u64)
    );
    assert_eq!(counts.written_bytes, written, "a reuse writes nothing");
    assert_eq!(
        counts.readback_bytes,
        2 * written,
        "every file is read back"
    );
}

#[test]
fn a_layout_the_locations_do_not_imply_is_refused_before_any_file() {
    let (dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    let mut reordered = locs.clone();
    reordered.swap(0, 1);
    assert!(matches!(
        pool.stage_extent(&reordered, &bodies),
        Err(Error::Corrupt(_))
    ));
    let mut truncated = locs.clone();
    truncated.truncate(2);
    assert!(matches!(
        pool.stage_extent(&truncated, &bodies[..2]),
        Err(Error::Corrupt(_))
    ));
    let mut swapped = bodies.clone();
    swapped.swap(0, 1);
    assert!(matches!(
        pool.stage_extent(&locs, &swapped),
        Err(Error::Corrupt(_))
    ));
    let mut changed = bodies.clone();
    changed[1][0] ^= 1;
    assert!(matches!(
        pool.stage_extent(&locs, &changed),
        Err(Error::Corrupt(_))
    ));
    assert_eq!(extent_files(dir.path()), 0, "no file was staged");
    let counts = *pool.code_counts();
    assert_eq!((counts.created, counts.written_bytes), (0, 0));
}

#[test]
fn a_damaged_piece_rewrites_its_whole_slot_file() {
    let (dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    let stage = pool.stage_extent(&locs, &bodies).unwrap();
    pool.confirm_extent(&stage).unwrap();
    let name = locs[0].code_name();
    let span = locs[1].extent.unwrap();
    let slot = locs[1].code_slots()[2];
    let file = path(dir.path(), slot, &name);
    let whole = fs::read(&file).unwrap();
    let mut damaged = whole.clone();
    damaged[span.offsets[2] + 3] ^= 0x40;
    fs::write(&file, &damaged).unwrap();
    let mut charges = bill(None, None);
    let mut seen = Vec::new();
    pool.repair_extent(&locs, &mut charges, |index, logical| {
        assert_eq!(logical, bodies[index].as_slice());
        seen.push(index);
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, (0..locs.len()).collect::<Vec<_>>());
    assert_eq!(
        fs::read(&file).unwrap(),
        whole,
        "the whole file is restored"
    );
    let work = charges.members[slot];
    assert_eq!(work.checked, pieces_in(&locs, slot));
    assert_eq!((work.damaged, work.missing), (1, 0));
    assert_eq!((work.created, work.repaired), (0, 1));
    assert_eq!(work.read_bytes, whole.len() as u64);
    assert_eq!(work.written_bytes, whole.len() as u64);
    assert_eq!(work.readback_bytes, whole.len() as u64);
    assert_eq!(charges.shard_bytes, halves(&locs));
    assert_eq!(charges.pair_rejections, 0);
    assert_eq!(
        sum(&charges.members, |m| m.written_bytes),
        whole.len() as u64
    );
    assert_eq!(sum(&charges.members, |m| m.read_bytes), 4 * halves(&locs));
    assert_eq!(sum(&charges.members, |m| m.checked), 4 * locs.len() as u64);
    assert_eq!(
        (charges.scanned_ranges, charges.through),
        (0, AFTER),
        "the caller owns the cursor"
    );
    for other in 0..SLOTS {
        assert!(
            other == slot || intact(dir.path(), other, &locs, &bodies).is_some(),
            "slot {other} lost its pieces"
        );
    }
}

#[test]
fn holding_one_group_checks_only_the_other_three() {
    let (_dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    pool.stage_extent(&locs, &bodies).unwrap();
    let held = 1u8;
    let mut charges = bill(None, Some(held));
    pool.repair_extent(&locs, &mut charges, |_, _| Ok(()))
        .unwrap();
    assert_eq!(sum(&charges.members, |m| m.read_bytes), 3 * halves(&locs));
    assert_eq!(sum(&charges.members, |m| m.checked), 3 * locs.len() as u64);
    assert_eq!(sum(&charges.members, |m| m.written_bytes), 0);
    for (slot, work) in charges.members.iter().enumerate() {
        if slot / 2 == held as usize {
            assert_eq!((work.checked, work.read_bytes), (0, 0), "slot {slot}");
        }
    }
}

#[test]
fn a_healthy_return_reads_its_group_and_one_helper_per_range() {
    let (_dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    pool.stage_extent(&locs, &bodies).unwrap();
    let mut charges = bill(Some(2), None);
    pool.repair_extent(&locs, &mut charges, |_, _| Ok(()))
        .unwrap();
    assert_eq!(sum(&charges.members, |m| m.read_bytes), 2 * halves(&locs));
    assert_eq!(sum(&charges.members, |m| m.written_bytes), 0);
    assert_eq!(charges.pair_rejections, 0);
    assert_eq!(charges.pair_checks, locs.len() as u64);
    assert_eq!(sum(&charges.members, |m| m.checked), 2 * locs.len() as u64);
    let target: u64 = (0..SLOTS)
        .filter(|slot| slot / 2 == 2)
        .map(|slot| charges.members[slot].read_bytes)
        .sum();
    assert_eq!(target, halves(&locs), "the returning group is read once");
    assert_eq!(
        sum(&charges.members, |m| m.read_bytes) - target,
        halves(&locs),
        "one helper piece per range"
    );
}

#[test]
fn an_empty_target_group_costs_two_donor_groups_one_write_and_one_readback() {
    let (dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    pool.stage_extent(&locs, &bodies).unwrap();
    let name = locs[0].code_name();
    let target = 3u8;
    let held = 0u8;
    let mut removed = 0;
    for slot in [2 * target as usize, 2 * target as usize + 1] {
        let file = path(dir.path(), slot, &name);
        if file.exists() {
            fs::remove_file(&file).unwrap();
            removed += 1;
        }
    }
    assert!(removed > 0, "the target group held a file");
    let mut charges = bill(Some(target), Some(held));
    pool.repair_extent(&locs, &mut charges, |index, logical| {
        assert_eq!(logical, bodies[index].as_slice());
        Ok(())
    })
    .unwrap();
    let half = halves(&locs);
    assert_eq!(sum(&charges.members, |m| m.read_bytes), 2 * half);
    assert_eq!(sum(&charges.members, |m| m.written_bytes), half);
    assert_eq!(sum(&charges.members, |m| m.readback_bytes), half);
    assert_eq!(sum(&charges.members, |m| m.created), removed as u64);
    assert_eq!(
        sum(&charges.members, |m| m.missing),
        locs.len() as u64,
        "a missing file counts every piece it held"
    );
    for slot in 0..SLOTS {
        let Some(bytes) = expected(dir.path(), slot, &locs, &bodies) else {
            continue;
        };
        assert_eq!(
            fs::read(path(dir.path(), slot, &name)).unwrap(),
            bytes,
            "slot {slot} does not hold its exact pieces"
        );
    }
}

#[test]
fn a_returning_group_heals_its_own_piece_from_an_extra_helper() {
    let (dir, tier, locs, bodies) = fixture();
    let pool = tier.pool().unwrap();
    pool.stage_extent(&locs, &bodies).unwrap();
    let name = locs[0].code_name();
    let span = locs[1].extent.unwrap();
    let slot = locs[1].code_slots()[2];
    let file = path(dir.path(), slot, &name);
    let whole = fs::read(&file).unwrap();
    let mut damaged = whole.clone();
    damaged[span.offsets[2]] ^= 1;
    fs::write(&file, &damaged).unwrap();
    let mut charges = bill(Some((slot / 2) as u8), None);
    pool.repair_extent(&locs, &mut charges, |_, _| Ok(()))
        .unwrap();
    assert_eq!(fs::read(&file).unwrap(), whole);
    let work = charges.members[slot];
    assert_eq!((work.damaged, work.repaired), (1, 1));
    assert_eq!(work.written_bytes, whole.len() as u64);
    assert_eq!(
        sum(&charges.members, |m| m.read_bytes),
        2 * halves(&locs) + locs[1].len().div_ceil(2) as u64,
        "only the rejected range needed a second helper"
    );
    assert_eq!(charges.pair_rejections, 1);
    assert_eq!(
        sum(&charges.members, |m| m.written_bytes),
        whole.len() as u64
    );
    for other in 0..SLOTS {
        assert!(
            other == slot || intact(dir.path(), other, &locs, &bodies).is_some(),
            "slot {other} was rewritten or lost"
        );
    }
}
