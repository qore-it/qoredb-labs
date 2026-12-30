//! Verify the membership delta, not merely the builder's checksums.
use crate::disk::{self, Meter};
use crate::model::{Manifest, Owner};
use crate::tape;
use crate::wire::{self, Handle, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

type Pairs = Vec<(u128, u64)>;

fn read_tail(
    dir: &Path,
    cut: &Manifest,
    owner: &Owner,
    skip: usize,
    blocked: &BTreeSet<u64>,
    m: &mut Meter,
) -> Result<Pairs> {
    let mut pairs = Vec::new();
    for i in skip..owner.slices.len() {
        for entry in crate::owner::read_slice(cut, dir, owner, i, blocked, m)? {
            pairs.push((
                wire::full(owner.prefix, owner.width, &entry.rem)?,
                entry.ordinal,
            ));
        }
    }
    Ok(pairs)
}

pub fn flush(
    dir: &Path,
    old: &Manifest,
    next: &Manifest,
    blocked: &BTreeSet<u64>,
    m: &mut Meter,
) -> Result<()> {
    let pages = disk::shape(next)?;
    need!(
        next.front.is_empty()
            && !old.front.is_empty()
            && next.through == old.coverage()
            && old.domain == next.domain
            && old.split_at == next.split_at
            && old.old_tape == next.old_tape,
        "cut"
    );
    let prefix_seals = old.through as usize * wire::ANSWER / wire::PAGE;
    need!(
        next.tape_seals.get(..prefix_seals) == old.tape_seals.get(..prefix_seals),
        "prior tape"
    );
    tape::verify_prefix(dir, old, m)?;
    let width = if old.split_at == 0 { 32 } else { 37 };
    let mut additions = BTreeMap::<u64, Pairs>::new();
    for cap in &old.front {
        let y = u128::from_be_bytes(wire::permute(&cap.name));
        let prefix = wire::prefix(y, width)?;
        let added = additions.entry(prefix).or_default();
        let rank = (old.find_owner(width, prefix).map_or(0, Owner::total) + added.len()) as u32;
        let expected = if width == 32 {
            Handle::Old {
                prefix: prefix as u32,
                rank,
            }
        } else {
            Handle::New { prefix, rank }
        };
        let answer = tape::answer(dir, next, cap.position, m)?;
        need!(
            answer.handle == expected.encode()? && answer.capsule(cap.name, cap.position)? == *cap,
            "tape binding"
        );
        added.push((y, cap.position));
    }
    for owner in &old.owners {
        if owner.width != width || !additions.contains_key(&owner.prefix) {
            need!(
                next.owner(owner.width, owner.prefix) == Some(owner),
                "off-path change"
            );
        }
    }
    for owner in &next.owners {
        let prior = old.owner(owner.width, owner.prefix);
        if Some(owner) == prior {
            continue;
        }
        need!(owner.width == width, "owner phase");
        let added = additions.remove(&owner.prefix).ok_or("unexpected owner")?;
        let kept = prior.map_or(0, |o| {
            o.slices
                .iter()
                .zip(&owner.slices)
                .take_while(|(l, r)| l == r)
                .count()
        });
        let mut expected = if let Some(previous) = prior {
            read_tail(dir, old, previous, kept, blocked, m)?
        } else {
            vec![]
        };
        expected.extend(added);
        need!(
            owner.slices[kept..].iter().all(|s| s.page >= old.next_page),
            "stale output"
        );
        need!(
            read_tail(dir, next, owner, kept, blocked, m)? == expected,
            "owner delta"
        );
    }
    need!(additions.is_empty(), "omitted owner");
    fresh(&pages, old.next_page, m)
}

// Neither a slice publication nor a format change can create a new
// sector with hidden occupants below its high-water mark.
fn fresh(pages: &disk::PageShape, first: u64, m: &mut Meter) -> Result<()> {
    for (_, (live, _, used)) in pages.range(first..) {
        need!(
            live[..usize::from(*used)].iter().all(|&b| b),
            "unused new slot"
        );
        m.checked_outputs += 1;
    }
    Ok(())
}

pub fn split(
    dir: &Path,
    old: &Manifest,
    next: &Manifest,
    blocked: &BTreeSet<u64>,
    m: &mut Meter,
) -> Result<()> {
    need!(
        old.domain == next.domain
            && old.split_at == 0
            && old.front.is_empty()
            && old.through == wire::SPLIT_AT
            && old.through == next.through
            && next.front.is_empty()
            && old.tape_seals == next.tape_seals
            && next.split_at == old.through,
        "split cut"
    );
    need!(
        next.owners
            .iter()
            .flat_map(|o| &o.slices)
            .all(|s| s.page >= old.next_page),
        "stale output"
    );
    let shape = disk::shape(next)?;
    fresh(&shape, old.next_page, m)?;
    let tape = std::fs::read(disk::tape_path(dir)).map_err(|_| "missing-tape")?;
    m.tape_reads += 1;
    m.tape_read_bytes += tape.len() as u64;
    disk::audit(dir, next, &tape, m)?;
    let mut names = |cut: &Manifest| -> Result<Pairs> {
        let mut pairs = vec![];
        for owner in cut.owners.iter().filter(|o| o.legacy.is_none()) {
            pairs.extend(read_tail(dir, cut, owner, 0, blocked, m)?);
        }
        pairs.sort_unstable();
        Ok(pairs)
    };
    need!(names(old)? == names(next)?, "split identities");
    Ok(())
}
