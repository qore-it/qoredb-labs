//! Fixed b=8,d=2 routing, carry plans and independent expected derivation.
use super::files::{Meter, Store, load_leaf};
use super::format::{
    ANSWER, Answer, B, D, Desc, LeafData, MAX_CHANGES, ORDINAL, Result, Selector, Slot, name_seal,
    need, ord_seal, sha256, tape_seal,
};
use super::journal::CellChange;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct UseStats {
    pub carry_right: u64,
    pub carry_left: u64,
    pub new_siblings: u64,
    pub pass_incoming: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Validation {
    pub touched: BTreeSet<u32>,
    pub leaf_loads: u64,
    pub tape_reads: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub policy: u64,
    pub before_digest: [u8; 32],
    pub ordinal: u64,
    pub after: Selector,
    pub changes: Vec<CellChange>,
    pub new_leaf: Option<(u32, Vec<u8>, [u8; 32])>,
    pub record: [u8; ANSWER],
    pub record_seal: [u8; 32],
    pub stats: UseStats,
    pub touched: BTreeSet<u32>,
}

#[derive(Debug)]
pub struct SubmitResult {
    pub ordinal: u64,
    pub replay: bool,
    pub stats: UseStats,
    pub validation: Validation,
}

fn load_cached(
    dir: &std::path::Path,
    desc: &Desc,
    cache: &mut BTreeMap<u32, LeafData>,
    touched: &mut BTreeSet<u32>,
    m: &mut Meter,
) -> Result<LeafData> {
    touched.insert(desc.id);
    if let Some(data) = cache.get(&desc.id) {
        return Ok(data.clone());
    }
    let data = load_leaf(dir, desc, m)?;
    cache.insert(desc.id, data.clone());
    Ok(data)
}

fn slot_changes(
    data: &LeafData,
    slot: usize,
    new: Option<Slot>,
    changes: &mut Vec<CellChange>,
) -> Result<()> {
    let old = data.slots[slot];
    let mut before = [0u8; 16];
    let mut after = [0u8; 16];
    let mut before_seal = [0u8; 32];
    let mut after_seal = [0u8; 32];
    if let Some(s) = old {
        before[..16].copy_from_slice(&s.name);
        before_seal = name_seal(data.scope, data.id, slot as u8, &s.name);
    }
    if let Some(s) = new {
        need(s.name.iter().any(|&b| b != 0) && s.ordinal != 0, "bad slot")?;
        after[..16].copy_from_slice(&s.name);
        after_seal = name_seal(data.scope, data.id, slot as u8, &s.name);
    }
    changes.push(CellChange {
        leaf: data.id,
        slot: slot as u8,
        lane: 0,
        before,
        before_len: 16,
        before_seal,
        after,
        after_len: 16,
        after_seal,
    });
    let mut before_o = [0u8; 16];
    let mut after_o = [0u8; 16];
    let mut before_os = [0u8; 32];
    let mut after_os = [0u8; 32];
    if let Some(s) = old {
        before_o[..ORDINAL].copy_from_slice(&s.ordinal.to_le_bytes());
        before_os = ord_seal(data.scope, data.id, slot as u8, &s.name, s.ordinal);
    }
    if let Some(s) = new {
        after_o[..ORDINAL].copy_from_slice(&s.ordinal.to_le_bytes());
        after_os = ord_seal(data.scope, data.id, slot as u8, &s.name, s.ordinal);
    }
    changes.push(CellChange {
        leaf: data.id,
        slot: slot as u8,
        lane: 1,
        before: before_o,
        before_len: ORDINAL as u8,
        before_seal: before_os,
        after: after_o,
        after_len: ORDINAL as u8,
        after_seal: after_os,
    });
    need(changes.len() <= MAX_CHANGES, "change cap")?;
    Ok(())
}

fn extremal(data: &LeafData, max: bool) -> Result<(usize, Slot)> {
    let mut out = None;
    for (idx, entry) in data.slots.iter().enumerate() {
        let Some(slot) = entry else { continue };
        match &out {
            None => out = Some((idx, *slot)),
            Some((_, best))
                if (max && slot.name > best.name) || (!max && slot.name < best.name) =>
            {
                out = Some((idx, *slot));
            }
            _ => {}
        }
    }
    out.ok_or("empty leaf")
}

struct Carry<'a> {
    dir: &'a Path,
    leaves: &'a mut [Desc],
    cache: &'a mut BTreeMap<u32, LeafData>,
    touched: &'a mut BTreeSet<u32>,
    changes: &'a mut Vec<CellChange>,
    stats: &'a mut UseStats,
    m: &'a mut Meter,
}

impl Carry<'_> {
    fn load(&mut self, desc: &Desc) -> Result<LeafData> {
        load_cached(self.dir, desc, self.cache, self.touched, self.m)
    }

    fn insert_partial(&mut self, idx: usize, carry: Slot) -> Result<()> {
        let desc = self.leaves[idx].clone();
        let mut next = self.load(&desc)?;
        let slot = next
            .slots
            .iter()
            .position(Option::is_none)
            .ok_or("no vacancy")?;
        slot_changes(&next, slot, Some(carry), self.changes)?;
        next.slots[slot] = Some(carry);
        self.leaves[idx] = next.desc()?;
        Ok(())
    }

    fn right(&mut self, start: usize, target: usize, incoming: Slot) -> Result<()> {
        let mut carry = incoming;
        for idx in start..=target {
            let desc = self.leaves[idx].clone();
            let data = self.load(&desc)?;
            if idx == target {
                return self.insert_partial(idx, carry);
            }
            let (slot, old) = extremal(&data, true)?;
            if carry.name > old.name {
                self.stats.pass_incoming += 1;
                continue;
            }
            need(carry.name != old.name, "duplicate name")?;
            let mut next = data;
            slot_changes(&next, slot, Some(carry), self.changes)?;
            next.slots[slot] = Some(carry);
            self.leaves[idx] = next.desc()?;
            carry = old;
            self.stats.carry_right += 1;
        }
        Err("carry right")
    }

    fn left(&mut self, start: usize, target: usize, incoming: Slot) -> Result<()> {
        let mut carry = incoming;
        for idx in (target + 1..=start).rev() {
            let desc = self.leaves[idx].clone();
            let data = self.load(&desc)?;
            let (slot, old) = extremal(&data, false)?;
            if carry.name < old.name {
                self.stats.pass_incoming += 1;
                continue;
            }
            need(carry.name != old.name, "duplicate name")?;
            let mut next = data;
            slot_changes(&next, slot, Some(carry), self.changes)?;
            next.slots[slot] = Some(carry);
            self.leaves[idx] = next.desc()?;
            carry = old;
            self.stats.carry_left += 1;
        }
        self.insert_partial(target, carry)
    }
}

pub(super) struct Derived {
    pub(super) after: Selector,
    pub(super) changes: Vec<CellChange>,
    pub(super) new_leaf: Option<LeafData>,
    pub(super) stats: UseStats,
    pub(super) touched: BTreeSet<u32>,
}

pub(super) fn derive(
    dir: &std::path::Path,
    old: &Selector,
    answer: Answer,
    ordinal: u64,
    m: &mut Meter,
) -> Result<Derived> {
    need(ordinal == old.through + 1, "ordinal sequence")?;
    need(matches!(answer.scope, 1 | 2), "scope")?;
    need(old.reserved < super::format::FRONT as u8, "ninth")?;
    let scope = answer.scope;
    let mut leaves = old.leaves.clone();
    let mut cache = BTreeMap::new();
    let mut touched = BTreeSet::new();
    let mut changes = Vec::new();
    let mut stats = UseStats::default();
    let mut new_leaf = None;
    let mut next_leaf = old.next_leaf;
    let (start, end) = old.scope_bounds(scope);
    let incoming = Slot {
        name: answer.name,
        ordinal,
    };
    if start == end {
        let id = next_leaf;
        next_leaf += 1;
        let mut data = LeafData::empty(id, scope)?;
        data.slots[0] = Some(incoming);
        let desc = data.desc()?;
        touched.insert(id);
        leaves.insert(start, desc);
        new_leaf = Some(data);
        stats.new_siblings += 1;
    } else {
        let route = old.route(scope, &answer.name).ok_or("route")?;
        let desc = leaves[route].clone();
        let data = load_cached(dir, &desc, &mut cache, &mut touched, m)?;
        for slot in data.slots.iter().flatten() {
            need(slot.name != answer.name, "duplicate name")?;
        }
        if data.count() < B {
            let mut next = data;
            let slot = next
                .slots
                .iter()
                .position(Option::is_none)
                .ok_or("no room")?;
            slot_changes(&next, slot, Some(incoming), &mut changes)?;
            next.slots[slot] = Some(incoming);
            leaves[route] = next.desc()?;
        } else {
            let mut vacancy = None;
            for k in 1..=D {
                let right = route.checked_add(k).filter(|&i| i < end);
                if let Some(ri) = right
                    && usize::from(leaves[ri].count) < B
                {
                    vacancy = Some((ri, true));
                    break;
                }
                let left = route.checked_sub(k).filter(|&i| i >= start);
                if let Some(li) = left
                    && usize::from(leaves[li].count) < B
                {
                    vacancy = Some((li, false));
                    break;
                }
            }
            if let Some((target, right)) = vacancy {
                let mut carry = Carry {
                    dir,
                    leaves: &mut leaves,
                    cache: &mut cache,
                    touched: &mut touched,
                    changes: &mut changes,
                    stats: &mut stats,
                    m,
                };
                if right {
                    carry.right(route, target, incoming)?;
                } else {
                    carry.left(route, target, incoming)?;
                }
            } else {
                let mut source = load_cached(dir, &desc, &mut cache, &mut touched, m)?;
                let (slot, old_max) = extremal(&source, true)?;
                let moved = if incoming.name > old_max.name {
                    stats.pass_incoming += 1;
                    incoming
                } else {
                    need(incoming.name != old_max.name, "duplicate name")?;
                    slot_changes(&source, slot, Some(incoming), &mut changes)?;
                    source.slots[slot] = Some(incoming);
                    leaves[route] = source.desc()?;
                    old_max
                };
                let id = next_leaf;
                next_leaf += 1;
                let mut sibling = LeafData::empty(id, scope)?;
                sibling.slots[0] = Some(moved);
                let sdesc = sibling.desc()?;
                touched.insert(id);
                leaves.insert(route + 1, sdesc);
                new_leaf = Some(sibling);
                stats.new_siblings += 1;
            }
        }
    }
    let mut after = old.clone();
    after.epoch = old.epoch.checked_add(1).ok_or("epoch wrap")?;
    after.prev = old.digest()?;
    after.through = ordinal;
    after.next_leaf = next_leaf;
    after.leaves = leaves;
    super::lookup::extend(dir, old, &mut after, answer, m)?;
    after.check()?;
    Ok(Derived {
        after,
        changes,
        new_leaf,
        stats,
        touched,
    })
}

pub(super) fn encode_new_leaf(data: &LeafData) -> (u32, Vec<u8>, [u8; 32]) {
    let raw = data.encode().to_vec();
    let digest = sha256(&raw);
    (data.id, raw, digest)
}

pub fn build_plan(
    store: &Store,
    selector: &Selector,
    answer: Answer,
    m: &mut Meter,
) -> Result<Plan> {
    let mut local = Meter::default();
    let derived = derive(
        &store.dir,
        selector,
        answer,
        selector.through + 1,
        &mut local,
    );
    m.plan_read_bytes += local.data_read_bytes + local.proof_read_bytes + local.header_read_bytes;
    let derived = derived?;
    let ordinal = selector.through + 1;
    let record = answer.encode();
    let record_seal = tape_seal(ordinal, &record);
    Ok(Plan {
        policy: store.gate.policy(),
        before_digest: selector.digest()?,
        ordinal,
        after: derived.after,
        changes: derived.changes,
        new_leaf: derived.new_leaf.as_ref().map(encode_new_leaf),
        record,
        record_seal,
        stats: derived.stats,
        touched: derived.touched,
    })
}
