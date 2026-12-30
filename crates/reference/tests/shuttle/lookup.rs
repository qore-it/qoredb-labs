//! Exact current lookup and two-way replay from pinned checked selectors.
use super::codec::{Capsule, Id};
use super::files::{
    Meter, Store, read_at, read_name_lane, read_ord_lane, tape_path, tape_seal_path,
};
use super::format::{ANSWER, Answer, Result, SEAL_GROUP, Selector, need, sha256, tape_seal};
use super::gate::{Gate, Reader};
use std::path::Path;

fn seals(dir: &Path, s: &Selector, index: u64, m: &mut Meter) -> Result<Vec<u8>> {
    let start = index * SEAL_GROUP;
    let len = (s.through - start).min(SEAL_GROUP);
    let mut block = vec![0; 32 * len as usize];
    read_at(&tape_seal_path(dir), 32 * start, &mut block)?;
    m.proof_reads += 1;
    m.proof_read_bytes += block.len() as u64;
    need(sha256(&block) == s.blocks[index as usize], "tape block")?;
    Ok(block)
}

pub fn extend(
    dir: &Path,
    old: &Selector,
    after: &mut Selector,
    answer: Answer,
    m: &mut Meter,
) -> Result<()> {
    let index = old.through / SEAL_GROUP;
    let mut last = if old.through.is_multiple_of(SEAL_GROUP) {
        vec![]
    } else {
        seals(dir, old, index, m)?
    };
    last.extend_from_slice(&tape_seal(old.through + 1, &answer.encode()));
    after.blocks.truncate(index as usize);
    after.blocks.push(sha256(&last));
    Ok(())
}

fn tape(store: &Store, s: &Selector, ordinal: u64, m: &mut Meter) -> Result<Capsule> {
    need(ordinal != 0 && ordinal <= s.through, "ordinal range")?;
    let i = ordinal - 1;
    let seals = seals(&store.dir, s, i / SEAL_GROUP, m)?;
    let slot = 32 * (i % SEAL_GROUP) as usize;
    let mut raw = [0; ANSWER];
    read_at(&tape_path(&store.dir), i * ANSWER as u64, &mut raw)?;
    m.tape_reads += 1;
    m.tape_read_bytes += ANSWER as u64;
    need(
        seals[slot..slot + 32] == tape_seal(ordinal, &raw),
        "tape binding",
    )?;
    Ok(Answer::decode(&raw)?.capsule(ordinal))
}

pub fn lookup(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    name: &Id,
    m: &mut Meter,
) -> Result<Option<Capsule>> {
    // Convenience for the old scoped fixture only.
    scoped(store, gate, reader, name[0], name, m)
}

pub fn scoped(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    scope: u8,
    name: &Id,
    m: &mut Meter,
) -> Result<Option<Capsule>> {
    need(matches!(scope, 1 | 2), "bad scope")?;
    let selector = store.check_pin(gate, reader, m)?;
    let Some(idx) = selector.route(scope, name) else {
        return Ok(None);
    };
    let desc = &selector.leaves[idx];
    let names = read_name_lane(&store.dir, desc, m)?;
    let Some(slot) = names.iter().position(|entry| entry.as_ref() == Some(name)) else {
        return Ok(None);
    };
    let ords = read_ord_lane(&store.dir, desc, &names, m)?;
    let ordinal = ords[slot].ok_or("missing ordinal")?;
    need(ordinal != 0 && ordinal <= selector.through, "ordinal range")?;
    let answer = tape(store, &selector, ordinal, m)?;
    need(
        answer.name == *name && answer.scope == scope,
        "tape binding",
    )?;
    Ok(Some(answer))
}

pub fn lookup_ordinal(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    ordinal: u64,
    m: &mut Meter,
) -> Result<Capsule> {
    let selector = store.check_pin(gate, reader, m)?;
    tape(store, &selector, ordinal, m)
}
