//! Verify actual sets, outside references and affected upper edges.
use super::{
    format::{
        Answer, FilePin, LeafPin, PivotFile, Prefix, ResidualFile, Result, Slot, Suffix, need,
    },
    gate::{Gate, Meter},
    route::Proposal,
    store::{Phase, Store},
};
use std::collections::{BTreeMap, BTreeSet};

type Members = BTreeMap<Suffix, u64>;

pub fn challenge(store: &Store, gate: &Gate, leaf: &LeafPin, m: &mut Meter) {
    let path = store.path(&leaf.pivot_pin);
    let mut raw = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        Store::open(&store.dir, gate, m).err(),
        Some("miss-selected-pivot")
    );
    assert!(gate.dirty());
    raw[0] ^= 1;
    std::fs::write(&path, &raw).unwrap();
    assert_eq!(
        Store::open(&store.dir, gate, m).err(),
        Some("selected-digest")
    );
    assert!(gate.dirty());
    raw[0] ^= 1;
    std::fs::write(path, raw).unwrap();
}

pub fn reject_position(store: &Store, gate: &Gate, plan: &Proposal, m: &mut Meter) {
    let inputs = plan
        .answers
        .iter()
        .copied()
        .zip(plan.ordinals.iter().copied())
        .collect::<Vec<_>>();
    assert_eq!(
        verify(store, gate, plan, &inputs, m),
        Err("membership delta")
    );
}

fn members(
    store: &Store,
    proposal: &Proposal,
    route: &[LeafPin],
    affected: &BTreeSet<u16>,
    new: bool,
    m: &mut Meter,
) -> Result<Members> {
    let mut map = Members::new();
    let prefix = proposal.prefix;
    let staged = |pin: &FilePin| proposal.new_files.iter().find(|f| &f.file.pin == pin);
    for (idx, pin) in route
        .iter()
        .enumerate()
        .filter(|(_, p)| affected.contains(&p.id))
    {
        let pivot = match staged(&pin.pivot_pin) {
            Some(f) if new => PivotFile::decode(&f.raw)?,
            _ => store.read_pivot(&pin.pivot_pin, prefix, pin.id, Phase::Validation, m)?,
        };
        need(pivot.pivot == pin.pivot, "pivot differs")?;
        let key = pin.pivot.suffix;
        need(
            map.insert(key, pin.pivot.ordinal).is_none(),
            "pivot duplicate",
        )?;
        if let Some(body) = &pin.residual_pin {
            let file = match staged(body) {
                Some(f) if new => ResidualFile::decode(&f.raw)?,
                _ => store.read_residual(body, prefix, pin.id, Phase::Validation, m)?,
            };
            need(
                file.slots.len() == usize::from(pin.residual_count),
                "body count",
            )?;
            for Slot { suffix, ordinal } in file.slots {
                need(
                    key < suffix && route.get(idx + 1).is_none_or(|r| suffix < r.pivot.suffix),
                    "interval",
                )?;
                need(map.insert(suffix, ordinal).is_none(), "body duplicate")?;
            }
        }
    }
    Ok(map)
}

pub fn verify(
    store: &Store,
    gate: &Gate,
    proposal: &Proposal,
    input: &[(Answer, u64)],
    m: &mut Meter,
) -> Result<()> {
    let prior = gate.route(proposal.prefix).unwrap_or_default();
    let route = &proposal.new_route;
    let mut affected = BTreeSet::new();
    for (idx, pin) in route.iter().enumerate() {
        let Some(i) = prior.iter().position(|r| r.id == pin.id) else {
            affected.insert(pin.id);
            continue;
        };
        let old_high = prior.get(i + 1).map(LeafPin::cut);
        let new_high = route.get(idx + 1).map(LeafPin::cut);
        if prior[i] != *pin || new_high.is_some_and(|h| old_high.is_none_or(|o| h < o)) {
            affected.insert(pin.id);
        }
    }
    need(
        prior.iter().map(|p| p.id).eq(route
            .iter()
            .filter(|p| prior.iter().any(|q| q.id == p.id))
            .map(|p| p.id)),
        "reassigned leaf",
    )?;
    let untouched = |p: &&LeafPin| !affected.contains(&p.id);
    need(
        prior
            .iter()
            .filter(untouched)
            .eq(route.iter().filter(untouched)),
        "changed sibling",
    )?;
    let mut expected = members(store, proposal, &prior, &affected, false, m)?;
    let actual = members(store, proposal, route, &affected, true, m)?;
    for (a, pos) in input {
        let key = Prefix::suffix(&a.name);
        need(
            proposal.prefix.split(key) == a.name && proposal.prefix.scope == a.scope,
            "scope",
        )?;
        need(expected.insert(key, *pos).is_none(), "repeated input")?;
    }
    need(expected == actual, "membership delta")?;
    need(
        actual.values().copied().collect::<BTreeSet<_>>().len() == actual.len(),
        "position reuse",
    )?;
    Ok(())
}
