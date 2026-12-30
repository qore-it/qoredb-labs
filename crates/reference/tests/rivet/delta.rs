//! Validate staged changes against the selected predecessor, not the builder.
use super::codec::{Capsule, Id};
use super::format::{self, Correction, Endpoint, Result, Root, Tape, need};
use super::lookup::{forward_root, ordinal_root, read_correction, read_page, read_tape};
use super::store::{self, Kind, Meter};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

fn append_bytes(cold: &Path, old: &Root, new: &Root, tape: Tape, m: &mut Meter) -> Result<()> {
    let span = format::tape_span(new.coverage())?;
    let sector = format::TAPE_SECTOR;
    let first = span.start / sector;
    need(new.tape[..first] == old.tape[..first], "old tape links")?;
    for (i, &link) in new.tape.iter().enumerate().skip(first) {
        let base = i * sector;
        let lo = span.start.max(base);
        let hi = span.end.min(base + sector);
        let mut expected = if let Some(&before) = old.tape.get(i) {
            store::read_blob_at(cold, before, Kind::Tape, m, None)?
        } else {
            vec![0; sector]
        };
        need(
            expected[lo - base..].iter().all(|&b| b == 0),
            "old tape padding",
        )?;
        expected[lo - base..hi - base]
            .copy_from_slice(&tape.encode()[lo - span.start..hi - span.start]);
        need(
            store::read_blob_at(cold, link, Kind::Tape, m, None)? == expected,
            "tape delta",
        )?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Member {
    name: Id,
    owner: Endpoint,
}

fn members(
    cold: &Path,
    root: &Root,
    touched: &BTreeSet<Endpoint>,
    m: &mut Meter,
) -> Result<BTreeMap<u64, Member>> {
    let mut out = BTreeMap::new();
    for &owner in touched {
        let Some((_, entries)) = read_page(cold, root, owner, m, None, &mut vec![])? else {
            continue;
        };
        for entry in entries {
            let name = if owner.side == 0 {
                format::make_name(owner.value, entry.opposite)
            } else {
                format::make_name(entry.opposite, owner.value)
            };
            need(
                entry.ordinal <= root.coverage()
                    && out.insert(entry.ordinal, Member { name, owner }).is_none(),
                "changed ordinal",
            )?;
        }
    }
    Ok(out)
}

fn correct_moves(
    cold: &Path,
    old: &Root,
    new: &Root,
    moves: Vec<(u64, Member)>,
    m: &mut Meter,
) -> Result<()> {
    need(moves.len() <= usize::from(old.augment_budget), "move limit")?;
    let mut blocks: BTreeMap<u64, Correction> = BTreeMap::new();
    let mut additions = BTreeSet::new();
    for (position, member) in moves {
        let tape = read_tape(cold, old, position, m, None, &mut vec![])?;
        let side = tape.side();
        need(
            tape.scope == member.owner.scope && tape.chosen == format::half(&member.name, side)?,
            "moved binding",
        )?;
        let missing = format::opposite_half(&member.name, side)?;
        let (sector, slot) = format::correction_address(position)?;
        if let std::collections::btree_map::Entry::Vacant(e) = blocks.entry(sector) {
            e.insert(read_correction(cold, old, sector, m, None, &mut vec![])?.0);
        }
        let block = blocks.get_mut(&sector).unwrap();
        if block.present(slot) {
            need(block.halves[slot] == missing, "old correction")?;
        } else {
            need(member.owner.side == side, "unrecorded move")?;
            block.set(slot, missing)?;
            additions.insert(sector);
        }
    }
    let changed = old
        .corrections
        .iter()
        .chain(&new.corrections)
        .map(|c| c.sector)
        .filter(|&s| old.correction(s) != new.correction(s))
        .collect::<BTreeSet<_>>();
    need(changed == additions, "correction set")?;
    for sector in changed {
        let actual = read_correction(cold, new, sector, m, None, &mut vec![])?.0;
        need(actual == blocks[&sector], "correction delta")?;
    }
    Ok(())
}

pub fn append(cold: &Path, old: &Root, new: &Root, cap: Capsule, m: &mut Meter) -> Result<()> {
    let last = new.front.last().ok_or("missing front")?;
    need(
        last.position == cap.position
            && last.scope == cap.scope
            && last.name == cap.name
            && last.tape.capsule(last.name, last.position) == cap,
        "append binding",
    )?;
    need(
        forward_root(cold, old, None, cap.scope, &cap.name, m)?
            .0
            .is_none(),
        "already issued",
    )?;
    append_bytes(cold, old, new, last.tape, m)?;
    let touched = old
        .pages
        .iter()
        .chain(&new.pages)
        .map(|p| p.owner)
        .filter(|&o| old.page(o) != new.page(o))
        .collect::<BTreeSet<_>>();
    need(
        touched.len() <= 1 + usize::from(old.augment_budget),
        "touched limit",
    )?;
    let before = members(cold, old, &touched, m)?;
    let mut after = members(cold, new, &touched, m)?;
    let initial = after.remove(&cap.position).ok_or("uncovered append")?;
    need(
        initial.name == cap.name
            && initial.owner == format::endpoint(cap.scope, last.tape.side(), &cap.name)?,
        "new identity",
    )?;
    let mut moves = vec![];
    for (position, member) in before {
        let next = after.remove(&position).ok_or("omitted member")?;
        need(
            member.name == next.name && member.owner.scope == next.owner.scope,
            "changed identity",
        )?;
        if member.owner != next.owner {
            moves.push((position, member));
        }
    }
    need(after.is_empty(), "stray member")?;
    correct_moves(cold, old, new, moves, m)
}

pub fn settle(cold: &Path, old: &Root, new: &Root, m: &mut Meter) -> Result<()> {
    for front in &old.front {
        let by_name = forward_root(cold, new, None, front.scope, &front.name, m)?
            .0
            .ok_or("settle missing")?;
        let by_position = ordinal_root(cold, new, None, front.position, m)?.0;
        for hit in [by_name, by_position] {
            need(
                hit.position == front.position && hit.name == front.name && hit.tape == front.tape,
                "settle binding",
            )?;
        }
    }
    Ok(())
}
