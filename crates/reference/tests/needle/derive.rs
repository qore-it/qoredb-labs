//! Derive Needle bootstrap/append proposals from the real selected state.
use super::codec::Capsule;
use super::format::{
    Answer, BasePin, FileKind, FilePin, High, MAX_ARENAS, MAX_PAGES, MAX_RULES, MembershipPage,
    PageKind, PageRef, Result, RouteFile, Rule, RuleFile, Slot, Suffix, need, route_name,
    rule_name, sha256, suffix_of,
};
use super::gate::{Gate, Meter};
use super::lookup::{Walk, walk};
use super::route::{BatchStats, Kind, NewFile, Proposal, TapeRec, answer_inputs};
use super::store::{Phase, Store};
use super::tenon_format::tape_seal;
use super::twine;
use std::collections::BTreeSet;

pub(super) fn make_tape(answers: &[Answer], ordinals: &[u64]) -> Vec<TapeRec> {
    answers
        .iter()
        .zip(ordinals.iter())
        .map(|(answer, ordinal)| {
            let record = answer.encode();
            TapeRec {
                ordinal: *ordinal,
                record,
                seal: tape_seal(*ordinal, &record),
            }
        })
        .collect()
}

pub(super) fn new_file(kind: FileKind, pin: FilePin, raw: Vec<u8>) -> NewFile {
    NewFile { kind, pin, raw }
}

pub(super) fn pinned(name: String, raw: Vec<u8>) -> (FilePin, Vec<u8>) {
    let digest = sha256(&raw);
    (
        FilePin {
            name,
            digest,
            bytes: raw.len() as u64,
        },
        raw,
    )
}

fn derive_bootstrap(
    gate: &Gate,
    arena: High,
    answers: &[Answer],
    ordinals: &[u64],
    generation: u64,
) -> Result<Proposal> {
    need(gate.arena_count() < MAX_ARENAS, "arena cap")?;
    let mut slots: Vec<Slot> = answers
        .iter()
        .zip(ordinals.iter())
        .map(|(answer, ordinal)| Slot {
            suffix: suffix_of(&answer.name),
            position: *ordinal,
        })
        .collect();
    slots.sort_by_key(|a| a.suffix);
    let page = MembershipPage::new(PageKind::Base, arena, slots)?;
    let pageraw = page.encode()?.to_vec();
    let pageref = PageRef {
        id: 1,
        digest: sha256(&pageraw),
    };
    let (pagepin, pageraw) = pinned(super::format::page_name(arena, 1), pageraw);
    let base = vec![BasePin {
        cut: page.slots[0].suffix,
        page: pageref,
    }];
    let rules = RuleFile {
        arena,
        rules: Vec::new(),
    }
    .encode()?;
    let (rulepin, rules) = pinned(rule_name(arena, generation), rules);
    let route = RouteFile {
        arena,
        generation,
        next_page: 2,
        base,
        packs: Vec::new(),
        rule_digest: rulepin.digest,
        rule_bytes: rulepin.bytes,
        rule_count: 0,
    };
    let rawroute = route.encode()?;
    let (routepin, rawroute) = pinned(route_name(arena, generation), rawroute);
    let stats = BatchStats {
        inputs: answers.len(),
        distinct_sources: 0,
        new_rules: 0,
        new_pages: 1,
        dest_page: 0,
        ..BatchStats::default()
    };
    Ok(Proposal {
        policy: gate.policy(),
        base_generation: gate.generation(),
        arena,
        kind: Kind::Bootstrap,
        answers: answers.to_vec(),
        ordinals: ordinals.to_vec(),
        new_files: vec![
            new_file(FileKind::Page, pagepin, pageraw),
            new_file(FileKind::Rule, rulepin, rules),
            new_file(FileKind::Route, routepin.clone(), rawroute),
        ],
        new_route: routepin,
        tape: make_tape(answers, ordinals),
        old_files: Vec::new(),
        generation,
        stats,
    })
}

fn derive_append(
    store: &Store,
    gate: &Gate,
    arena: High,
    answers: &[Answer],
    ordinals: &[u64],
    phase: Phase,
    m: &mut Meter,
) -> Result<Proposal> {
    let generation = gate.next_generation()?;
    let old_pin = gate.route_pin(arena).ok_or("missing route")?;
    let old_route = store.read_route(arena, &old_pin, phase, m)?;
    let old_rules = store.read_rule(arena, &old_route, phase, m)?;
    if old_rules.rules.len() + answers.len() > MAX_RULES || old_route.live_pages() + 1 > MAX_PAGES {
        if old_rules.rules.is_empty() && old_route.packs.is_empty() {
            return Err("fold cap");
        }
        return Err("fold required");
    }
    let new_pack_id = old_route.next_page;
    let next_page = new_pack_id.checked_add(1).ok_or("page wrap")?;
    let mut new_rules = Vec::with_capacity(answers.len());
    let mut sources = BTreeSet::new();
    let mut failed = 0u64;
    let mut max_coord = 0u16;
    let mut max_failed = 0u16;
    for answer in answers {
        let suffix = suffix_of(&answer.name);
        let (page_id, page) = match walk(
            store,
            arena,
            &old_route,
            Some(&old_rules),
            &suffix,
            phase,
            m,
        )? {
            Walk::Hit(_) => return Err("present"),
            Walk::Miss { page_id, page } => (page_id, page),
        };
        let occupants: Vec<&Suffix> = page.slots.iter().map(|s| &s.suffix).collect();
        let chosen = twine::choose(&suffix, &occupants)?;
        m.predicate_evals += chosen.evals;
        failed += u64::from(chosen.failed);
        max_coord = max_coord.max(chosen.a);
        max_failed = max_failed.max(chosen.failed);
        sources.insert(page_id);
        new_rules.push(Rule::from_coordinate(
            page_id,
            new_pack_id,
            chosen.a,
            chosen.value,
        )?);
    }
    let mut slots: Vec<Slot> = answers
        .iter()
        .zip(ordinals.iter())
        .map(|(answer, ordinal)| Slot {
            suffix: suffix_of(&answer.name),
            position: *ordinal,
        })
        .collect();
    slots.sort_by_key(|a| a.suffix);
    let pack = MembershipPage::new(PageKind::Pack, arena, slots)?;
    let packraw = pack.encode()?.to_vec();
    let packref = PageRef {
        id: new_pack_id,
        digest: sha256(&packraw),
    };
    let (packpin, packraw) = pinned(super::format::page_name(arena, new_pack_id), packraw);
    let mut all_rules = old_rules.rules.clone();
    let new_rule_count = all_rules.len() + new_rules.len();
    all_rules.extend(new_rules);
    let rules_raw = RuleFile {
        arena,
        rules: all_rules,
    }
    .encode()?;
    let (rulepin, rules_raw) = pinned(rule_name(arena, generation), rules_raw);
    let mut packs = old_route.packs.clone();
    packs.push(packref);
    let route = RouteFile {
        arena,
        generation,
        next_page,
        base: old_route.base.clone(),
        packs,
        rule_digest: rulepin.digest,
        rule_bytes: rulepin.bytes,
        rule_count: new_rule_count as u16,
    };
    let rawroute = route.encode()?;
    let (routepin, rawroute) = pinned(route_name(arena, generation), rawroute);
    let old_files = vec![old_pin, old_route.rule_pin()];
    let stats = BatchStats {
        inputs: answers.len(),
        distinct_sources: sources.len(),
        new_rules: new_rule_count - old_rules.rules.len(),
        new_pages: 1,
        dest_page: new_pack_id,
        failed_coordinates: failed,
        max_coordinate: max_coord,
        max_failed,
        ..BatchStats::default()
    };
    Ok(Proposal {
        policy: gate.policy(),
        base_generation: gate.generation(),
        arena,
        kind: Kind::Append,
        answers: answers.to_vec(),
        ordinals: ordinals.to_vec(),
        new_files: vec![
            new_file(FileKind::Page, packpin, packraw),
            new_file(FileKind::Rule, rulepin, rules_raw),
            new_file(FileKind::Route, routepin.clone(), rawroute),
        ],
        new_route: routepin,
        tape: make_tape(answers, ordinals),
        old_files,
        generation,
        stats,
    })
}

pub(super) fn derive(
    store: &Store,
    gate: &Gate,
    arena: High,
    answers: &[Answer],
    ordinals: &[u64],
    phase: Phase,
    m: &mut Meter,
) -> Result<Proposal> {
    if gate.route_pin(arena).is_none() {
        derive_bootstrap(gate, arena, answers, ordinals, gate.next_generation()?)
    } else {
        derive_append(store, gate, arena, answers, ordinals, phase, m)
    }
}

pub fn build_batch(
    store: &Store,
    gate: &Gate,
    capsules: &[Capsule],
    m: &mut Meter,
) -> Result<Proposal> {
    let (arena, answers, ordinals) = answer_inputs(capsules, gate)?;
    store.open_reader(gate, m)?;
    derive(
        store,
        gate,
        arena,
        &answers,
        &ordinals,
        Phase::Derivation,
        m,
    )
}
