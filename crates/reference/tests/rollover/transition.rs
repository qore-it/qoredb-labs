//! Validate one extension or physical replacement against the selected
//! root. A valid path to the new unit alone cannot prove continuity.
use super::{
    codec::Ordinal,
    files::{read_node, read_root},
    schema::{RUN_SIZE, Refusal},
    tree::{NodeAddr, RootMeta, Slot, TreeWork, digit_at, prefix_at},
};
use std::path::Path;

fn address(meta: &RootMeta) -> Slot {
    Slot::Child {
        path: meta.root_path.clone(),
        bytes: meta.root_bytes,
        digest: meta.root_digest,
    }
}

fn children(
    root: &Path,
    domain: &str,
    slot: Slot,
    level: u8,
    segment: Ordinal,
    work: &mut TreeWork,
) -> Result<Vec<Option<Slot>>, Refusal> {
    let Slot::Child {
        path,
        digest,
        bytes,
    } = slot
    else {
        return Err(Refusal::WrongNode);
    };
    let addr = NodeAddr {
        path,
        digest,
        bytes,
        level,
        prefix: prefix_at(segment, level)?,
    };
    Ok(read_node(root, domain, &addr, work)?.slots)
}

pub fn check(
    root: &Path,
    domain: &str,
    next: &RootMeta,
    segment: Ordinal,
    work: &mut TreeWork,
) -> Result<(), Refusal> {
    let old = read_root(root, domain, work)?;
    next.validate(domain)?;
    if next.revision != old.revision.checked_add(1).ok_or(Refusal::Overflow)? {
        return Err(Refusal::StaleSelection);
    }
    let append = segment.0 == u128::from(old.segments);
    if segment.0 > u128::from(old.segments)
        || next.segments
            != old
                .segments
                .checked_add(u64::from(append))
                .ok_or(Refusal::Overflow)?
    {
        return Err(Refusal::Gap);
    }
    let mut before = Some(address(&old));
    let mut after = address(next);
    for level in (1..=next.height).rev() {
        let mut right = children(root, domain, after, level, segment, work)?;
        let mut left = if level > old.height {
            let mut slots = vec![None; right.len()];
            slots[0] = before;
            slots
        } else if let Some(slot) = before {
            children(root, domain, slot, level, segment, work)?
        } else {
            vec![None; right.len()]
        };
        let digit = digit_at(segment, level)?;
        after = right[digit].take().ok_or(Refusal::Gap)?;
        before = left[digit].take();
        if left != right {
            return Err(Refusal::ContentMismatch);
        }
    }
    let Slot::Unit(unit) = after else {
        return Err(Refusal::WrongNode);
    };
    if unit.segment != segment || unit.records != RUN_SIZE as u64 {
        return Err(Refusal::WrongCount);
    }
    match (before, append) {
        (None, true) => Ok(()),
        (Some(Slot::Unit(old)), false) if old.logical_digest == unit.logical_digest => Ok(()),
        _ => Err(Refusal::ContentMismatch),
    }
}

#[test]
fn replacing_an_address_cannot_rewrite_its_neighbours() {
    use super::{
        files::write_node,
        format::Format,
        schema::DOMAIN,
        support::{segment_records, tree_records},
        tree_ops::{TreeStore, create_tree, seal_unit, stage_put, try_commit},
    };
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let all = tree_records();
    let first = segment_records(&all, 0);
    let second = segment_records(&all, 1);
    let mut work = TreeWork::default();
    let (initial, _) = create_tree(dir, DOMAIN, Format::V1, "first", &first, &mut work).unwrap();
    let entry = seal_unit(
        dir,
        DOMAIN,
        Ordinal(1),
        Format::V2,
        "second",
        &second,
        &mut work,
    )
    .unwrap();
    let candidate = stage_put(dir, DOMAIN, &initial, entry, &mut work).unwrap();
    let mut broken = candidate.clone();
    let addr = NodeAddr {
        path: candidate.root_path.clone(),
        digest: candidate.root_digest,
        bytes: candidate.root_bytes,
        level: 1,
        prefix: Ordinal::ZERO,
    };
    let mut node = read_node(dir, DOMAIN, &addr, &mut work).unwrap();
    node.slots[0] = None;
    (broken.root_path, broken.root_digest, broken.root_bytes) =
        write_node(dir, 2, &node, &mut work).unwrap();
    assert_eq!(
        try_commit(dir, DOMAIN, &broken, Ordinal(1), &second, &mut work),
        Err(Refusal::ContentMismatch)
    );
    assert_eq!(read_root(dir, DOMAIN, &mut work).unwrap(), initial);
    try_commit(dir, DOMAIN, &candidate, Ordinal(1), &second, &mut work).unwrap();
    assert_eq!(
        try_commit(dir, DOMAIN, &candidate, Ordinal(1), &second, &mut work),
        Err(Refusal::StaleSelection)
    );
    assert!(
        seal_unit(
            dir,
            DOMAIN,
            Ordinal(1),
            Format::V2,
            "second",
            &second,
            &mut work
        )
        .is_err()
    );
    let reopened = TreeStore::open(dir, DOMAIN, &mut work).unwrap();
    assert_eq!(
        reopened.read_record(Ordinal::ZERO, &mut work).unwrap(),
        Some(all[0].clone())
    );
}
