//! Lookup from the selected sorted base, first matching rule, exact terminal check.
use super::codec::Capsule;
use super::format::{
    FilePin, High, MAX_RULES, MembershipPage, Name, PageKind, Result, RouteFile, RuleFile,
    SUFFIX_BYTES, Suffix, high_of, need, suffix_of,
};
use super::gate::{Gate, Meter, Reader};
use super::store::{Phase, Store};
use super::twine;

pub enum Walk {
    Hit(u64),
    Miss { page_id: u32, page: MembershipPage },
}

pub fn walk(
    store: &Store,
    arena: High,
    route: &RouteFile,
    rules: Option<&RuleFile>,
    suffix: &Suffix,
    phase: Phase,
    m: &mut Meter,
) -> Result<Walk> {
    m.route_checks += 1;
    m.route_cut_checks += route.base.len() as u64;
    m.route_cut_bytes += route.base.len() as u64 * SUFFIX_BYTES as u64;
    let idx = route.select_base(suffix);
    let mut current = route.base[idx].page;
    let mut kind = PageKind::Base;
    let mut hops = 0u64;
    // A destination cannot be used as a source before its own
    // publication. One chronological pass therefore implements FIFO.
    for rule in rules.into_iter().flat_map(|r| &r.rules) {
        m.inspected_rules += 1;
        if rule.source != current.id {
            continue;
        }
        m.rule_tests += 1;
        m.predicate_evals += 1;
        let (a, value) = rule.coordinate();
        if twine::eval(suffix, a) != value {
            continue;
        }
        let (next, next_kind) = route.page_ref(rule.dest).ok_or("rule-dest")?;
        need(
            next_kind == PageKind::Pack && next.id > current.id,
            "rule-order",
        )?;
        (current, kind) = (next, next_kind);
        hops += 1;
        m.rule_matches += 1;
        m.edge_hops += 1;
        m.max_edge_hops = m.max_edge_hops.max(hops);
        need(hops <= MAX_RULES as u64, "edge cap")?;
    }
    let page = store.read_page(arena, &current, kind, phase, m)?;
    if let Some(position) = page.find(suffix) {
        return Ok(Walk::Hit(position));
    }
    Ok(Walk::Miss {
        page_id: current.id,
        page,
    })
}

pub struct Resident {
    pin: FilePin,
    route: RouteFile,
    rules: Option<RuleFile>,
    reader: Reader,
}

impl Resident {
    pub fn load(
        store: &Store,
        reader: Reader,
        arena: High,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<Self> {
        let gate = &store.gate;
        store.check_pin(gate, &reader, m)?;
        let pin = gate.route_pin(arena).ok_or("missing route")?;
        let route = store.read_route(arena, &pin, phase, m)?;
        let rules = if route.rule_count > 0 {
            Some(store.read_rule(arena, &route, phase, m)?)
        } else {
            None
        };
        if phase == Phase::Cold {
            m.cold_refills += 1;
        }
        Ok(Self {
            reader,
            pin,
            route,
            rules,
        })
    }
    pub fn find(
        &self,
        store: &Store,
        scope: u8,
        name: &Name,
        m: &mut Meter,
    ) -> Result<Option<Capsule>> {
        let gate = &store.gate;
        store.check_pin(gate, &self.reader, m)?;
        let arena = high_of(scope, name);
        need(
            arena == self.route.arena && gate.route_pin(arena).as_ref() == Some(&self.pin),
            "cache-binding",
        )?;
        match walk(
            store,
            arena,
            &self.route,
            self.rules.as_ref(),
            &suffix_of(name),
            Phase::Lookup,
            m,
        )? {
            Walk::Hit(pos) => {
                let c = lookup_ordinal(store, gate, &self.reader, pos, m)?;
                need(c.scope == scope && c.name == *name, "tape-binding")?;
                Ok(Some(c))
            }
            Walk::Miss { .. } => Ok(None),
        }
    }
}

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
    let arena = high_of(scope, name);
    if gate.route_pin(arena).is_none() {
        return Ok(None);
    }
    Resident::load(store, *reader, arena, Phase::Lookup, m)?.find(store, scope, name, m)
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
