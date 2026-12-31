//! Checked local fold: materialize one arena into a fresh dense base and reset its rules.
use super::derive::{new_file, pinned};
use super::format::{
    BasePin, FileKind, High, MAX_BASE_PAGES, MAX_PAGES, MembershipPage, PageKind, PageRef, Result,
    RouteFile, RuleFile, SLOTS, Slot, need, page_name, route_name, rule_name, sha256,
};
use super::gate::{Gate, Meter, Writer};
use super::route::{BatchStats, Interrupt, Kind, Proposal, publish_proposal};
use super::store::{Phase, Store, route_pins};
use super::validate::compare_expected;
use std::collections::BTreeMap;

fn sorted_members(
    store: &Store,
    arena: High,
    route: &RouteFile,
    phase: Phase,
    m: &mut Meter,
) -> Result<Vec<Slot>> {
    let mut slots = Vec::new();
    for base in &route.base {
        let page = store.read_page(arena, &base.page, PageKind::Base, phase, m)?;
        slots.extend(page.slots);
    }
    for pack in &route.packs {
        let page = store.read_page(arena, pack, PageKind::Pack, phase, m)?;
        slots.extend(page.slots);
    }
    slots.sort_by_key(|a| a.suffix);
    for slot in &slots {
        slot.validate()?;
    }
    need(
        slots.windows(2).all(|w| w[0].suffix < w[1].suffix),
        "duplicate-member",
    )?;
    Ok(slots)
}

fn derive_fold(
    store: &Store,
    gate: &Gate,
    arena: High,
    generation: u64,
    phase: Phase,
    m: &mut Meter,
) -> Result<Proposal> {
    let old_pin = gate.route_pin(arena).ok_or("missing route")?;
    let old_route = store.read_route(arena, &old_pin, phase, m)?;
    let _old_rules = store.read_rule(arena, &old_route, phase, m)?;
    let slots = sorted_members(store, arena, &old_route, phase, m)?;
    let pages_needed = slots.len().div_ceil(SLOTS);
    need(
        (1..=MAX_BASE_PAGES.min(MAX_PAGES)).contains(&pages_needed),
        "fold cap",
    )?;
    let mut next_page = old_route.next_page;
    let mut base = Vec::with_capacity(pages_needed);
    let mut new_files = Vec::with_capacity(pages_needed + 2);
    for chunk in slots.chunks(SLOTS) {
        let id = next_page;
        next_page = next_page.checked_add(1).ok_or("page wrap")?;
        let page = MembershipPage::new(PageKind::Base, arena, chunk.to_vec())?;
        let raw = page.encode()?.to_vec();
        let page_ref = PageRef {
            id,
            digest: sha256(&raw),
        };
        let (pin, raw) = pinned(page_name(arena, id), raw);
        new_files.push(new_file(FileKind::Page, pin, raw));
        base.push(BasePin {
            cut: chunk[0].suffix,
            page: page_ref,
        });
    }
    let rules_raw = RuleFile {
        arena,
        rules: Vec::new(),
    }
    .encode()?;
    let (rule_pin, rules_raw) = pinned(rule_name(arena, generation), rules_raw);
    let route = RouteFile {
        arena,
        generation,
        next_page,
        base,
        packs: Vec::new(),
        rule_digest: rule_pin.digest,
        rule_bytes: rule_pin.bytes,
        rule_count: 0,
    };
    let (route_pin, route_raw) = pinned(route_name(arena, generation), route.encode()?);
    new_files.push(new_file(FileKind::Rule, rule_pin, rules_raw));
    new_files.push(new_file(FileKind::Route, route_pin.clone(), route_raw));
    let mut old_files = vec![old_pin, old_route.rule_pin()];
    old_files.extend(route_pins(&old_route));
    let stats = BatchStats {
        new_pages: pages_needed,
        fold_members: slots.len() as u64,
        fold_old_pages: old_route.live_pages() as u64,
        fold_new_pages: pages_needed as u64,
        ..BatchStats::default()
    };
    Ok(Proposal {
        policy: gate.policy(),
        base_generation: gate.generation(),
        arena,
        kind: Kind::Fold,
        answers: Vec::new(),
        ordinals: Vec::new(),
        new_files,
        new_route: route_pin,
        tape: Vec::new(),
        old_files,
        generation,
        stats,
    })
}

pub fn validate_fold(store: &Store, gate: &Gate, proposal: &Proposal, m: &mut Meter) -> Result<()> {
    need(proposal.kind == Kind::Fold, "wrong-kind")?;
    need(
        proposal.answers.is_empty() && proposal.ordinals.is_empty(),
        "wrong-input",
    )?;
    need(proposal.tape.is_empty(), "wrong-tape")?;
    let old_pin = gate.route_pin(proposal.arena).ok_or("missing route")?;
    let old_route = store.read_route(proposal.arena, &old_pin, Phase::Validation, m)?;
    let _ = store.read_rule(proposal.arena, &old_route, Phase::Validation, m)?;
    let old_slots = sorted_members(store, proposal.arena, &old_route, Phase::Validation, m)?;
    for slot in &old_slots {
        need(
            slot.position != 0 && slot.position <= gate.through(),
            "ordinal-range",
        )?;
        let answer = store.read_tape(gate, slot.position, m)?;
        let name = super::format::name_of(proposal.arena, &slot.suffix);
        need(
            answer.scope == proposal.arena[0] && answer.name == name,
            "fold-answer",
        )?;
    }
    let mut old_map = BTreeMap::new();
    for slot in &old_slots {
        need(
            old_map.insert(slot.suffix, slot.position).is_none(),
            "duplicate-member",
        )?;
    }
    let mut candidate_map = BTreeMap::new();
    let mut candidate_pages = Vec::new();
    for file in &proposal.new_files {
        if file.kind != FileKind::Page {
            continue;
        }
        let raw: &[u8; super::format::PAGE_BYTES] =
            file.raw.as_slice().try_into().map_err(|_| "fold-page")?;
        let page = MembershipPage::decode(raw)?;
        need(
            page.arena == proposal.arena && page.kind == PageKind::Base,
            "fold-page",
        )?;
        for slot in &page.slots {
            need(
                candidate_map.insert(slot.suffix, slot.position).is_none(),
                "fold-duplicate",
            )?;
        }
        candidate_pages.push(page);
    }
    need(candidate_map == old_map, "fold-member")?;
    let expected = derive_fold(
        store,
        gate,
        proposal.arena,
        proposal.generation,
        Phase::Validation,
        m,
    )?;
    compare_expected(proposal, &expected)?;
    m.validation_sets += 1;
    m.validation_pages += candidate_pages.len() as u64;
    m.validation_members += old_slots.len() as u64;
    Ok(())
}

pub fn fold_arena(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    arena: High,
    interrupt: Interrupt,
    m: &mut Meter,
) -> Result<super::route::SubmitResult> {
    store.check_writer(gate, writer, m)?;
    let generation = gate.next_generation()?;
    let proposal = derive_fold(store, gate, arena, generation, Phase::Derivation, m)?;
    publish_proposal(store, gate, writer, &proposal, &[], interrupt, m)
}
