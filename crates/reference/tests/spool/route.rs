//! Shuttle b=8,d=2 routing inside one owner, COW proposals and validation.
use super::codec::Capsule;
use super::format::{
    Answer, B, D, FRONT, Leaf, MAX_LEAVES, Owner, Prefix, Result, Slot, need, route_index,
    tape_seal,
};
use super::gate::{Gate, Meter, OwnerPin, Reader, Staged, Writer};
use super::owner::{OwnerFile, encode_owner};
use super::store::{Store, owner_filename};
use super::validate::validate_proposal;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct UseStats {
    pub carry_right: u64,
    pub carry_left: u64,
    pub new_leaves: u64,
    pub pass_incoming: u64,
    pub moves: u64,
    pub max_span: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Insert,
    Recode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interrupt {
    None,
    BeforeSwitch,
    AfterSwitch,
}

#[derive(Clone)]
pub struct Proposal {
    pub policy: u64,
    pub kind: Kind,
    pub prefix: Prefix,
    pub owner: Owner,
    pub file: OwnerFile,
    pub ordinal: u64,
    pub record: Option<[u8; super::format::ANSWER]>,
    pub record_seal: Option<[u8; 32]>,
    pub stats: UseStats,
}

impl Proposal {
    pub fn reseal(&mut self, owner: Owner) -> Result<()> {
        let file = encode_owner(&owner)?;
        self.owner = owner;
        self.file = file;
        Ok(())
    }
}

#[derive(Debug)]
pub struct SubmitResult {
    pub kind: Kind,
    pub ordinal: u64,
    pub replay: bool,
    pub stats: UseStats,
}

fn extremal(leaf: &Leaf, max: bool) -> Result<(usize, Slot)> {
    let mut out = None;
    for (idx, entry) in leaf.slots.iter().enumerate() {
        let Some(slot) = entry else { continue };
        match out {
            None => out = Some((idx, *slot)),
            Some((_, best))
                if (max && slot.suffix > best.suffix) || (!max && slot.suffix < best.suffix) =>
            {
                out = Some((idx, *slot));
            }
            _ => {}
        }
    }
    out.ok_or("empty leaf")
}

fn put(leaf: &mut Leaf, slot: Slot) -> Result<()> {
    let idx = leaf
        .slots
        .iter()
        .position(Option::is_none)
        .ok_or("no room")?;
    leaf.slots[idx] = Some(slot);
    Ok(())
}

pub fn derive_owner(
    old: Option<&Owner>,
    prefix: Prefix,
    incoming: Slot,
    width: u8,
    generation: u64,
) -> Result<(Owner, UseStats)> {
    let mut stats = UseStats::default();
    if let Some(source) = old {
        need(
            source.prefix() == prefix && source.width == width,
            "old-owner",
        )?;
        for leaf in &source.leaves {
            for slot in leaf.slots.iter().flatten() {
                need(slot.suffix != incoming.suffix, "duplicate-name")?;
            }
        }
        let mut leaves = source.leaves.clone();
        let mut next_leaf = source.next_leaf;
        let cuts = source.cuts()?;
        let route = route_index(&cuts, incoming.suffix)?;
        if leaves[route].count() < B {
            put(&mut leaves[route], incoming)?;
            stats.moves += 1;
        } else {
            let mut vacant = None;
            for k in 1..=D {
                if let Some(ri) = route.checked_add(k).filter(|&i| i < leaves.len())
                    && leaves[ri].count() < B
                {
                    vacant = Some((ri, true, k));
                    break;
                }
                if let Some(li) = route.checked_sub(k)
                    && leaves[li].count() < B
                {
                    vacant = Some((li, false, k));
                    break;
                }
            }
            if let Some((target, right, span)) = vacant {
                stats.max_span = stats.max_span.max(span as u8);
                let mut carry = incoming;
                if right {
                    for (idx, leaf) in leaves.iter_mut().enumerate().take(target + 1).skip(route) {
                        if idx == target {
                            put(leaf, carry)?;
                            stats.moves += 1;
                            continue;
                        }
                        let (si, best) = extremal(leaf, true)?;
                        if carry.suffix > best.suffix {
                            stats.pass_incoming += 1;
                            continue;
                        }
                        need(carry.suffix != best.suffix, "duplicate-name")?;
                        let old_slot = leaf.slots[si].unwrap();
                        leaf.slots[si] = Some(carry);
                        carry = old_slot;
                        stats.carry_right += 1;
                        stats.moves += 1;
                    }
                } else {
                    let mut idx = route;
                    while idx > target {
                        let leaf = &mut leaves[idx];
                        let (si, best) = extremal(leaf, false)?;
                        if carry.suffix < best.suffix {
                            stats.pass_incoming += 1;
                            idx -= 1;
                            continue;
                        }
                        need(carry.suffix != best.suffix, "duplicate-name")?;
                        let old_slot = leaf.slots[si].unwrap();
                        leaf.slots[si] = Some(carry);
                        carry = old_slot;
                        stats.carry_left += 1;
                        stats.moves += 1;
                        idx -= 1;
                    }
                    put(&mut leaves[target], carry)?;
                    stats.moves += 1;
                }
            } else {
                need(leaves.len() < MAX_LEAVES, "owner leaf cap")?;
                stats.max_span = stats.max_span.max(1);
                let (si, best) = extremal(&leaves[route], true)?;
                let moved = if incoming.suffix > best.suffix {
                    stats.pass_incoming += 1;
                    incoming
                } else {
                    need(incoming.suffix != best.suffix, "duplicate-name")?;
                    leaves[route].slots[si] = Some(incoming);
                    stats.moves += 1;
                    best
                };
                let id = next_leaf;
                next_leaf = next_leaf.checked_add(1).ok_or("leaf allocator")?;
                let mut leaf = Leaf::empty(id);
                leaf.slots[0] = Some(moved);
                leaves.insert(route + 1, leaf);
                stats.new_leaves += 1;
            }
        }
        let owner = Owner {
            scope: prefix.scope,
            high: prefix.high,
            width,
            generation,
            next_leaf,
            leaves,
        };
        owner.validate()?;
        Ok((owner, stats))
    } else {
        let mut leaf = Leaf::empty(1);
        leaf.slots[0] = Some(incoming);
        stats.new_leaves = 1;
        stats.moves = 1;
        let owner = Owner {
            scope: prefix.scope,
            high: prefix.high,
            width,
            generation,
            next_leaf: 2,
            leaves: vec![leaf],
        };
        owner.validate()?;
        Ok((owner, stats))
    }
}

pub fn build_proposal(
    store: &Store,
    gate: &Gate,
    capsule: &Capsule,
    m: &mut Meter,
) -> Result<Proposal> {
    let answer = Answer::from_capsule(capsule)?;
    let prefix = Prefix::of(answer.scope, &answer.name);
    let ordinal = gate.next_position()?;
    need(gate.reserved() < FRONT as u8, "ninth")?;
    let old_pin = gate.owner(prefix);
    let old = if let Some(pin) = &old_pin {
        Some(store.load_owner_full(pin, m, false)?)
    } else {
        None
    };
    if let Some(source) = &old {
        need(source.prefix() == prefix, "old-prefix")?;
    }
    let width = old
        .as_ref()
        .map_or(u8::from(ordinal > super::format::ordinal_limit(0)), |o| {
            o.width
        });
    let slot = Slot {
        suffix: Prefix::suffix(&answer.name),
        ordinal,
    };
    slot.validate(width)?;
    let (owner, stats) = derive_owner(old.as_ref(), prefix, slot, width, gate.next_generation()?)?;
    let file = encode_owner(&owner)?;
    let record = answer.encode();
    Ok(Proposal {
        policy: gate.policy(),
        kind: Kind::Insert,
        prefix,
        owner,
        file,
        ordinal,
        record: Some(record),
        record_seal: Some(tape_seal(ordinal, &record)),
        stats,
    })
}

pub fn build_recode(store: &Store, gate: &Gate, prefix: Prefix, m: &mut Meter) -> Result<Proposal> {
    let pin = gate.owner(prefix).ok_or("miss-prefix")?;
    let old = store.load_owner_full(&pin, m, false)?;
    need(old.width == 0, "already-wide")?;
    let mut owner = old;
    owner.width = 1;
    owner.generation = gate.next_generation()?;
    owner.validate()?;
    let file = encode_owner(&owner)?;
    Ok(Proposal {
        policy: gate.policy(),
        kind: Kind::Recode,
        prefix,
        owner,
        file,
        ordinal: gate.through(),
        record: None,
        record_seal: None,
        stats: UseStats::default(),
    })
}

pub fn publish_proposal(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    proposal: &Proposal,
    capsule: Option<&Capsule>,
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<SubmitResult> {
    store.check_writer(gate, writer, m)?;
    need(proposal.policy == writer.policy, "old-proposal")?;
    validate_proposal(store, gate, proposal, capsule, m)?;
    let old = gate.owner(proposal.prefix);
    let new_pin = OwnerPin {
        generation: proposal.owner.generation,
        name: owner_filename(proposal.prefix, proposal.owner.generation),
        digest: proposal.file.root,
        chunks: proposal.file.chunks,
        bytes: proposal.file.raw.len() as u64,
    };
    let tape = match proposal.kind {
        Kind::Insert => Some((
            proposal.ordinal,
            proposal.record_seal.ok_or("tape-plan")?,
            proposal.record.ok_or("tape-plan")?,
        )),
        Kind::Recode => None,
    };
    need(
        !store
            .owner_path(&new_pin)
            .try_exists()
            .map_err(|_| "owner stat")?,
        "occupied-owner",
    )?;
    gate.begin_staged(Staged {
        prefix: proposal.prefix,
        old: old.clone(),
        new: new_pin.clone(),
        tape: tape.map(|(ordinal, seal, _)| (ordinal, seal)),
        committed: false,
    })?;
    m.replacement_overlap_bytes += old.as_ref().map_or(0, |pin| pin.bytes) + new_pin.bytes;
    store.write_owner(&new_pin, &proposal.file.raw, m)?;
    if let Some((ordinal, seal, record)) = tape {
        store.write_tape_append(ordinal, &record, &seal, m)?;
    }
    if interrupt == Interrupt::BeforeSwitch {
        return Err("interrupted-before-switch");
    }
    gate.commit_staged()?;
    m.carry_right += proposal.stats.carry_right;
    m.carry_left += proposal.stats.carry_left;
    m.new_leaves += proposal.stats.new_leaves;
    m.pass_incoming += proposal.stats.pass_incoming;
    m.moves += proposal.stats.moves;
    match proposal.kind {
        Kind::Insert => m.records_submitted += 1,
        Kind::Recode => m.recodes += 1,
    }
    if interrupt == Interrupt::AfterSwitch {
        return Err("interrupted-after-switch");
    }
    if let Some(old_pin) = &old {
        store.retire_owner(old_pin, m)?;
    }
    gate.finish_clean();
    writer.generation = gate.generation();
    Ok(SubmitResult {
        kind: proposal.kind,
        ordinal: if proposal.kind == Kind::Insert {
            proposal.ordinal
        } else {
            gate.through()
        },
        replay: false,
        stats: proposal.stats,
    })
}

pub fn submit(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    capsule: &Capsule,
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<SubmitResult> {
    store.check_writer(gate, writer, m)?;
    let answer = Answer::from_capsule(capsule)?;
    let reader = Reader {
        generation: writer.generation,
        policy: writer.policy,
    };
    if let Some(existing) =
        super::lookup::lookup_name(store, gate, &reader, answer.scope, &answer.name, m)?
    {
        let old = Answer::from_capsule(&existing)?;
        need(old.encode() == answer.encode(), "changed-intent")?;
        need(
            capsule.position == 0 || capsule.position == existing.position,
            "wrong-position",
        )?;
        return Ok(SubmitResult {
            kind: Kind::Insert,
            ordinal: existing.position,
            replay: true,
            stats: UseStats::default(),
        });
    }
    let proposal = build_proposal(store, gate, capsule, m)?;
    publish_proposal(store, gate, writer, &proposal, Some(capsule), interrupt, m)
}
