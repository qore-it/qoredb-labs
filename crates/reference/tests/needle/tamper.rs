//! Re-sealing helpers for adversarial Needle proposal probes.
use super::format::{FileKind, High, PageKind, PageRef, RouteFile, Rule, RuleFile, sha256};
use super::gate::Meter;
use super::route::Proposal;
use super::store::{Phase, Store};

pub(super) fn rewrite_rule_file(prop: &mut Proposal, rules: &[Rule]) {
    let arena = RouteFile::decode(
        &prop
            .new_files
            .iter()
            .find(|f| f.kind == FileKind::Route)
            .unwrap()
            .raw,
    )
    .unwrap()
    .arena;
    let raw = RuleFile {
        arena,
        rules: rules.to_vec(),
    }
    .encode()
    .unwrap();
    let rule_file = prop
        .new_files
        .iter_mut()
        .find(|f| f.kind == FileKind::Rule)
        .unwrap();
    rule_file.pin.digest = sha256(&raw);
    rule_file.pin.bytes = raw.len() as u64;
    rule_file.raw = raw;
}

pub(super) fn repair_route_rule_pin(prop: &mut Proposal) {
    let rule_pin = prop
        .new_files
        .iter()
        .find(|f| f.kind == FileKind::Rule)
        .unwrap()
        .pin
        .clone();
    let route_file = prop
        .new_files
        .iter_mut()
        .find(|f| f.kind == FileKind::Route)
        .unwrap();
    let mut route = RouteFile::decode(&route_file.raw).unwrap();
    route.rule_digest = rule_pin.digest;
    route.rule_bytes = rule_pin.bytes;
    let raw = route.encode().unwrap();
    route_file.pin.digest = sha256(&raw);
    route_file.pin.bytes = raw.len() as u64;
    route_file.raw = raw;
}

pub(super) fn repair_page_route(prop: &mut Proposal, page_id: u32) {
    let page_pin = prop
        .new_files
        .iter()
        .find(|f| f.kind == FileKind::Page)
        .unwrap()
        .pin
        .clone();
    let route_file = prop
        .new_files
        .iter_mut()
        .find(|f| f.kind == FileKind::Route)
        .unwrap();
    let mut route = RouteFile::decode(&route_file.raw).unwrap();
    for pack in &mut route.packs {
        if pack.id == page_id {
            pack.digest = page_pin.digest;
        }
    }
    for base in &mut route.base {
        if base.page.id == page_id {
            base.page.digest = page_pin.digest;
        }
    }
    let raw = route.encode().unwrap();
    route_file.pin.digest = sha256(&raw);
    route_file.pin.bytes = raw.len() as u64;
    route_file.raw = raw;
}

pub(super) fn reseal(prop: &mut Proposal) {
    for file in &mut prop.new_files {
        file.pin.digest = sha256(&file.raw);
        file.pin.bytes = file.raw.len() as u64;
        if file.kind == FileKind::Route {
            prop.new_route = file.pin.clone();
        }
    }
}

pub(super) fn file_mut(prop: &mut Proposal, kind: FileKind) -> &mut super::route::NewFile {
    prop.new_files.iter_mut().find(|f| f.kind == kind).unwrap()
}

pub(super) fn no_write(delta: &Meter) -> bool {
    delta.route_write_bytes == 0
        && delta.rule_write_bytes == 0
        && delta.page_write_bytes == 0
        && delta.tape_write_bytes == 0
        && delta.retired_files == 0
}

pub(super) fn old_page(
    store: &Store,
    arena: High,
    source: u32,
    m: &mut Meter,
) -> (PageRef, PageKind) {
    let pin = store.gate.route_pin(arena).unwrap();
    let route = store.read_route(arena, &pin, Phase::Validation, m).unwrap();
    route.page_ref(source).unwrap()
}

pub(super) fn page_id_of(prop: &Proposal, _kind: FileKind) -> u32 {
    let route = RouteFile::decode(
        &prop
            .new_files
            .iter()
            .find(|f| f.kind == FileKind::Route)
            .unwrap()
            .raw,
    )
    .unwrap();
    route.packs.last().unwrap().id
}

pub(super) fn candidate_rules(prop: &Proposal) -> RuleFile {
    RuleFile::decode(
        &prop
            .new_files
            .iter()
            .find(|f| f.kind == FileKind::Rule)
            .unwrap()
            .raw,
    )
    .unwrap()
}
