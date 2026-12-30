//! Independent old/new set, position, prefix and cut validation.
use super::codec::Capsule;
use super::format::{Answer, Name, Owner, Prefix, Result, Suffix, need, route_index, tape_seal};
use super::gate::{Gate, Meter};
use super::owner::decode_owner_file;
use super::route::{Kind, Proposal};
use super::store::Store;
use std::collections::{BTreeMap, BTreeSet};

pub fn validate_transition(
    old: Option<&Owner>,
    prefix: Prefix,
    scope: u8,
    name: &Name,
    ordinal: u64,
    new: &Owner,
) -> Result<()> {
    need(new.prefix() == prefix && new.scope == scope, "wrong-prefix")?;
    let mut old_map: BTreeMap<Suffix, u64> = BTreeMap::new();
    if let Some(source) = old {
        for slot in source.leaves.iter().flat_map(|l| l.slots.iter().flatten()) {
            need(
                old_map.insert(slot.suffix, slot.ordinal).is_none(),
                "old-duplicate",
            )?;
        }
    }
    let incoming = Prefix::suffix(name);
    need(!old_map.contains_key(&incoming), "duplicate-name")?;
    let cuts = new.cuts()?;
    let mut seen = BTreeSet::new();
    let mut count = 0usize;
    for (idx, leaf) in new.leaves.iter().enumerate() {
        for slot in leaf.slots.iter().flatten() {
            count += 1;
            need(seen.insert(slot.suffix), "duplicate-member")?;
            if slot.suffix == incoming {
                need(slot.ordinal == ordinal, "wrong-position")?;
            } else if let Some(&old_ord) = old_map.get(&slot.suffix) {
                need(slot.ordinal == old_ord, "wrong-position")?;
            } else {
                return Err("wrong-member");
            }
            need(route_index(&cuts, slot.suffix)? == idx, "wrong-cut")?;
        }
    }
    need(
        count == old_map.len() + 1 && seen.contains(&incoming),
        "omitted-member",
    )?;
    for suffix in old_map.keys() {
        need(seen.contains(suffix), "omitted-member")?;
    }
    Ok(())
}

pub fn validate_proposal(
    store: &Store,
    gate: &Gate,
    proposal: &Proposal,
    capsule: Option<&Capsule>,
    m: &mut Meter,
) -> Result<()> {
    match proposal.kind {
        Kind::Insert => {
            let capsule = capsule.ok_or("missing-capsule")?;
            let answer = Answer::from_capsule(capsule)?;
            let prefix = Prefix::of(answer.scope, &answer.name);
            need(proposal.prefix == prefix, "wrong-prefix")?;
            need(gate.reserved() < super::format::FRONT as u8, "ninth")?;
            let ordinal = gate.next_position()?;
            need(proposal.ordinal == ordinal, "wrong-ordinal")?;
            need(
                capsule.position == 0 || capsule.position == ordinal,
                "wrong-position",
            )?;
            let decoded = decode_owner_file(
                &proposal.file.raw,
                &proposal.file.root,
                proposal.file.chunks,
            )?;
            need(decoded == proposal.owner, "proposal-decode")?;
            need(decoded.prefix() == prefix, "wrong-prefix")?;
            need(
                decoded.generation == gate.next_generation()?,
                "wrong-generation",
            )?;
            let old_pin = gate.owner(prefix);
            let old = if let Some(pin) = &old_pin {
                Some(store.load_owner_full(pin, m, true)?)
            } else {
                None
            };
            if let Some(source) = &old {
                need(source.prefix() == prefix, "old-prefix")?;
                need(decoded.width == source.width, "width-change")?;
                need(decoded.generation > source.generation, "old-generation")?;
            } else {
                need(
                    decoded.width == u8::from(ordinal > super::format::ordinal_limit(0)),
                    "first-width",
                )?;
            }
            validate_transition(
                old.as_ref(),
                prefix,
                answer.scope,
                &answer.name,
                ordinal,
                &decoded,
            )?;
            let incoming = super::format::Slot {
                suffix: Prefix::suffix(&answer.name),
                ordinal,
            };
            let (expected, stats) = super::route::derive_owner(
                old.as_ref(),
                prefix,
                incoming,
                decoded.width,
                decoded.generation,
            )?;
            need(decoded == expected && proposal.stats == stats, "placement")?;
            let record = answer.encode();
            need(
                proposal.record == Some(record)
                    && proposal.record_seal == Some(tape_seal(ordinal, &record)),
                "wrong-tape",
            )?;
            let (records, seals) = store.tape_lengths()?;
            need(
                records == gate.through() && seals == gate.through(),
                "old-tape",
            )?;
            m.validation_sets += 1;
            m.validation_members += decoded.slots_count() as u64;
        }
        Kind::Recode => {
            need(capsule.is_none(), "recode-input")?;
            need(proposal.ordinal == gate.through(), "wrong-ordinal")?;
            let decoded = decode_owner_file(
                &proposal.file.raw,
                &proposal.file.root,
                proposal.file.chunks,
            )?;
            need(decoded == proposal.owner, "proposal-decode")?;
            need(decoded.prefix() == proposal.prefix, "wrong-prefix")?;
            need(
                decoded.generation == gate.next_generation()?,
                "wrong-generation",
            )?;
            let pin = gate.owner(proposal.prefix).ok_or("miss-prefix")?;
            let old = store.load_owner_full(&pin, m, true)?;
            need(old.prefix() == proposal.prefix, "old-prefix")?;
            need(decoded.width == 1 && old.width == 0, "recode-width")?;
            need(
                decoded.next_leaf == old.next_leaf && decoded.leaves.len() == old.leaves.len(),
                "wrong-route",
            )?;
            for (before, after) in old.leaves.iter().zip(&decoded.leaves) {
                need(
                    before.id == after.id && before.slots == after.slots,
                    "changed-data",
                )?;
            }
            need(
                proposal.record.is_none() && proposal.record_seal.is_none(),
                "recode-tape",
            )?;
            let (records, seals) = store.tape_lengths()?;
            need(
                records == gate.through() && seals == gate.through(),
                "old-tape",
            )?;
            m.validation_sets += 1;
            m.validation_members += decoded.slots_count() as u64;
        }
    }
    Ok(())
}
