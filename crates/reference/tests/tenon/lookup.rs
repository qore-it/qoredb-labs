//! Name projection by resident cuts/pivot equality and residual body; tape replay.
use super::codec::Capsule;
use super::format::{Name, Prefix, Result, Suffix, need, route_index};
use super::gate::{Gate, Meter, Reader};
use super::store::{Phase, Store};

pub fn lookup_name(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    scope: u8,
    name: &Name,
    m: &mut Meter,
) -> Result<Option<Capsule>> {
    store.check_pin(gate, reader, m)?;
    need(matches!(scope, 1 | 2), "bad-scope")?;
    let prefix = Prefix::of(scope, name);
    let Some(route) = gate.route(prefix) else {
        return Ok(None);
    };
    m.route_checks += 1;
    m.route_minima_bytes += 20 * route.len() as u64;
    let cuts: Vec<Suffix> = route.iter().map(|leaf| leaf.cut()).collect();
    let suffix = Prefix::suffix(name);
    if suffix < cuts[0] {
        let leaf = &route[0];
        let pivot = store.read_pivot(&leaf.pivot_pin, prefix, leaf.id, Phase::Lookup, m)?;
        need(pivot.pivot == leaf.pivot, "resident-pivot")?;
        need(suffix < leaf.pivot.suffix, "route-cut")?;
        return Ok(None);
    }
    let idx = route_index(&cuts, suffix)?;
    let leaf = &route[idx];
    let pivot = store.read_pivot(&leaf.pivot_pin, prefix, leaf.id, Phase::Lookup, m)?;
    need(pivot.pivot == leaf.pivot, "resident-pivot")?;
    if suffix == leaf.pivot.suffix {
        let ordinal = leaf.pivot.ordinal;
        need(ordinal != 0 && ordinal <= gate.through(), "ordinal-range")?;
        let capsule = store.read_tape(gate, ordinal, m)?;
        need(
            capsule.scope == scope && capsule.name == prefix.split(suffix),
            "tape-binding",
        )?;
        return Ok(Some(capsule));
    }
    let Some(pin) = &leaf.residual_pin else {
        return Ok(None);
    };
    let residual = store.read_residual(pin, prefix, leaf.id, Phase::Lookup, m)?;
    need(
        residual.slots.len() == usize::from(leaf.residual_count),
        "residual-count",
    )?;
    let next = route.get(idx + 1).map(|leaf| leaf.pivot.suffix);
    for slot in &residual.slots {
        need(slot.suffix > leaf.pivot.suffix, "misplaced-boundary")?;
        if let Some(next) = next {
            need(slot.suffix < next, "wrong-cut")?;
        }
    }
    let Some(slot) = residual.slots.iter().find(|slot| slot.suffix == suffix) else {
        return Ok(None);
    };
    need(
        slot.ordinal != 0 && slot.ordinal <= gate.through(),
        "ordinal-range",
    )?;
    let capsule = store.read_tape(gate, slot.ordinal, m)?;
    need(
        capsule.scope == scope && capsule.name == prefix.split(suffix),
        "tape-binding",
    )?;
    Ok(Some(capsule))
}

pub fn lookup_ordinal(
    store: &Store,
    gate: &Gate,
    reader: &Reader,
    ordinal: u64,
    m: &mut Meter,
) -> Result<Capsule> {
    store.check_pin(gate, reader, m)?;
    need(ordinal != 0 && ordinal <= gate.through(), "ordinal-range")?;
    store.read_tape(gate, ordinal, m)
}
