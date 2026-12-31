//! Shared synthetic rows and independent lookup helpers.
use super::codec::Capsule;
use super::format::{High, Name, Result, Suffix, name_of};
use super::gate::{Gate, Meter};
use super::lookup::{lookup_name, lookup_ordinal};
use super::store::Store;

pub fn suffix_value(v: u64) -> Suffix {
    let mut suffix = [0u8; 13];
    suffix[5..].copy_from_slice(&v.to_be_bytes());
    suffix
}

pub fn high_for(scope: u8, high16: u16) -> High {
    [scope, scope, (high16 >> 8) as u8, high16 as u8]
}

pub fn name_for(scope: u8, high16: u16, suffix: &Suffix) -> Name {
    name_of(high_for(scope, high16), suffix)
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
