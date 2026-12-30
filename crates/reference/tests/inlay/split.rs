//! Verify newly sealed split candidates against their predecessor.
use crate::{
    admit, checks,
    disk::{self, Meter},
    model::Manifest,
    owner,
    store::Trial,
    wire,
};
use std::{collections::BTreeSet, fs};

pub fn challenge(source: &Trial) -> Vec<&'static str> {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    checks::clone_dir(&source.dir, dir).unwrap();
    let old = &source.manifest;
    let mut next = old.clone();
    let blocked = BTreeSet::new();
    let mut meter = Meter::default();
    let (mut owners, mut outs) = owner::split_owners(old, dir, &blocked, &mut meter).unwrap();
    owner::pack_and_seal(dir, true, &mut outs, &mut owners, &mut meter).unwrap();
    next.owners = owners;
    next.next_page = disk::read_alloc(dir).unwrap();
    next.epoch += 1;
    next.split_at = wire::SPLIT_AT;
    next.old_tape = disk::sha(&fs::read(disk::tape_path(dir)).unwrap());
    let test = |new: &Manifest| admit::split(dir, old, new, &blocked, &mut Meter::default());
    assert_eq!(test(&next), Ok(()));
    let mut errors = Vec::new();

    let mut bad = next.clone();
    bad.owners
        .iter_mut()
        .flat_map(|o| &mut o.slices)
        .next()
        .unwrap()
        .page = old.next_page - 1;
    errors.push(test(&bad).unwrap_err());
    let mut bad = next.clone();
    let legacy = bad
        .owners
        .iter_mut()
        .find_map(|o| o.legacy.as_mut())
        .unwrap();
    legacy.packed[0] ^= 1;
    errors.push(test(&bad).unwrap_err());

    let slice = next
        .owners
        .iter()
        .flat_map(|o| &o.slices)
        .find(|s| usize::from(s.used) < wire::SLOTS)
        .unwrap();
    let path = disk::page_path(dir, slice.page);
    let raw = fs::read(&path).unwrap();
    let reseal = |data: &[u8], used: u8| {
        fs::write(&path, data).unwrap();
        let mut bad = next.clone();
        for s in bad
            .owners
            .iter_mut()
            .flat_map(|o| &mut o.slices)
            .filter(|s| s.page == slice.page)
        {
            s.used = used;
            s.digest = disk::sha(data);
        }
        test(&bad).unwrap_err()
    };
    let mut duplicate = raw.clone();
    duplicate.copy_within(
        wire::HEADER..wire::HEADER + wire::SLOT,
        wire::HEADER + usize::from(slice.used) * wire::SLOT,
    );
    errors.push(reseal(&duplicate, slice.used + 1));

    // A validly encoded different ID, same branch, child and ordinal.
    let mut renamed = raw;
    renamed[wire::HEADER + 6] = b'~';
    errors.push(reseal(&renamed, slice.used));
    assert_eq!(
        errors,
        [
            "stale output",
            "ordinal binding",
            "unused new slot",
            "split identities"
        ]
    );
    disk::selected(dir, source.gate.selected, old.epoch, &mut meter).unwrap();
    errors
}
