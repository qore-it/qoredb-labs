//! Shared synthetic rows and independent lookup/state helpers.
use super::codec::Capsule;
use super::format::{Leaf, LeafPin, Name, Prefix, Result, Suffix};
use super::gate::{Gate, Meter};
use super::lookup::{lookup_name, lookup_ordinal};
use super::store::{Phase, Store};

pub fn suffix_value(v: u64) -> Suffix {
    let mut s = [0u8; 12];
    s[4..].copy_from_slice(&v.to_be_bytes());
    s
}

pub fn name_for(high: u32, suffix: Suffix) -> Name {
    let mut name = [0u8; 16];
    name[..4].copy_from_slice(&high.to_be_bytes());
    name[4..].copy_from_slice(&suffix);
    name
}

pub fn capsule(scope: u8, name: Name, tag: u64) -> Capsule {
    let mut intent = [0u8; 32];
    intent[..8].copy_from_slice(&tag.to_le_bytes());
    let mut origin = [0u8; 40];
    origin[..8].copy_from_slice(&tag.to_le_bytes());
    Capsule {
        scope,
        name,
        intent,
        origin,
        position: 0,
        events: (tag & 0xffff) as u16,
        conflict: [0; 5],
    }
}

pub fn same(a: &Capsule, b: &Capsule) -> bool {
    a.scope == b.scope
        && a.name == b.name
        && a.intent == b.intent
        && a.origin == b.origin
        && a.events == b.events
        && a.conflict == b.conflict
}

pub fn check_all(store: &Store, gate: &Gate, rows: &[Capsule], m: &mut Meter) -> Result<()> {
    let reader = store.open_reader(gate, m)?;
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_name(store, gate, &reader, row.scope, &row.name, m)?.ok_or("miss-row")?;
        assert!(same(&got, row));
        assert_eq!(got.position, idx as u64 + 1);
        let reverse = lookup_ordinal(store, gate, &reader, idx as u64 + 1, m)?;
        assert!(same(&reverse, row));
    }
    Ok(())
}

pub fn load_leaf(store: &Store, prefix: Prefix, pin: &LeafPin, m: &mut Meter) -> Result<Leaf> {
    let pivot = store.read_pivot(&pin.pivot_pin, prefix, pin.id, Phase::Derivation, m)?;
    assert_eq!(pivot.pivot, pin.pivot);
    let mut leaf = Leaf::new(pin.id, pin.pivot);
    if let Some(rpin) = &pin.residual_pin {
        let residual = store.read_residual(rpin, prefix, pin.id, Phase::Derivation, m)?;
        assert_eq!(residual.slots.len(), usize::from(pin.residual_count));
        for (i, slot) in residual.slots.iter().enumerate() {
            leaf.residuals[i] = Some(*slot);
        }
    } else {
        assert_eq!(pin.residual_count, 0);
    }
    leaf.validate()?;
    Ok(leaf)
}
