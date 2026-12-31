//! Fail-closed interrupted publication recovery on both sides of the local switch.
use super::format::{
    ANSWER, FilePin, High, MembershipPage, PAGE_BYTES, Result, RouteFile, RuleFile, SEAL, need,
    route_name, sha256,
};
use super::gate::{Meter, Recovery};
use super::store::{Store, read_at_file, safe_name, seal_path, tape_path};
use super::tenon_format::{Answer, tape_seal};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::path::Path;

fn io<T>(result: std::io::Result<T>, error: &'static str) -> Result<T> {
    result.map_err(|_| error)
}

fn truncate_file(path: &Path, target: u64, m: &mut Meter) -> Result<()> {
    let file = io(OpenOptions::new().write(true).open(path), "miss-tape")?;
    let len = io(file.metadata(), "miss-tape")?.len();
    need(len >= target, "missing prior tape")?;
    if len > target {
        io(file.set_len(target), "truncate")?;
        io(file.sync_all(), "truncate sync")?;
        m.tape_truncated_bytes += len - target;
    }
    Ok(())
}

fn verify_recovery_file(
    store: &Store,
    arena: High,
    pin: &FilePin,
    m: &mut Meter,
) -> Result<Vec<u8>> {
    safe_name(&pin.name)?;
    let raw = fs::read(store.path(pin)).map_err(|_| "miss-recovery")?;
    m.recovery_read_bytes += raw.len() as u64;
    need(raw.len() as u64 == pin.bytes, "recovery-length")?;
    need(sha256(&raw) == pin.digest, "recovery-digest")?;
    if pin.name.starts_with("rt-") {
        let route = RouteFile::decode(&raw)?;
        need(route.arena == arena, "recovery-arena")?;
        need(
            pin.name == route_name(arena, route.generation),
            "recovery-name",
        )?;
    } else if pin.name.starts_with("rl-") {
        let rules = RuleFile::decode(&raw)?;
        need(rules.arena == arena, "recovery-arena")?;
    } else if pin.name.starts_with("pg-") {
        let decoded: &[u8; PAGE_BYTES] =
            raw.as_slice().try_into().map_err(|_| "recovery-length")?;
        let page = MembershipPage::decode(decoded)?;
        need(page.arena == arena, "recovery-arena")?;
    } else {
        return Err("recovery-name");
    }
    Ok(raw)
}
pub fn recover(store: &Store, m: &mut Meter) -> Result<Recovery> {
    let Some(staged) = store.gate.staged() else {
        need(!store.gate.dirty(), "dirty-no-staged")?;
        return Ok(Recovery::Clean);
    };
    if !staged.committed {
        let through = store.gate.through();
        truncate_file(&tape_path(&store.dir), through * ANSWER as u64, m)?;
        truncate_file(&seal_path(&store.dir), through * SEAL as u64, m)?;
        let mut removed = false;
        for file in &staged.new_files {
            let path = store.path(file);
            if io(path.try_exists(), "stat abandoned")? {
                let len = fs::metadata(&path).map_err(|_| "stat abandoned")?.len();
                fs::remove_file(&path).map_err(|_| "abandon new")?;
                m.abandoned_files += 1;
                m.abandoned_bytes += len;
                removed = true;
            }
        }
        if removed {
            io(
                File::open(&store.dir).and_then(|d| d.sync_all()),
                "dir sync",
            )?;
        }
        store.gate.rollback_clean();
        m.recovery_rollbacks += 1;
        return Ok(Recovery::RolledBack);
    }
    let end = store.gate.through();
    need(store.tape_lengths()? == (end, end), "tape cut")?;
    let selected = store.gate.route_pin(staged.arena).ok_or("missing route")?;
    need(selected == staged.new_route, "selected-route")?;
    let baseline = verify_recovery_file(store, staged.arena, &selected, m)?;
    let route = RouteFile::decode(&baseline)?;
    let mut selected_rules = None;
    let mut new_pages = BTreeSet::new();
    need(
        staged.footprint == (route.live_pages() as u16, route.rule_count),
        "recovery-counts",
    )?;
    for pin in &staged.new_files {
        if pin == &selected {
            continue;
        }
        let raw = verify_recovery_file(store, staged.arena, pin, m)?;
        if pin.name.starts_with("rl-") {
            need(pin == &route.rule_pin(), "recovery-rule")?;
            let rules = RuleFile::decode(&raw)?;
            route.validate_rules(&rules)?;
            need(
                selected_rules.replace(rules).is_none(),
                "recovery-duplicate",
            )?;
        } else if pin.name.starts_with("pg-") {
            let page = route
                .base
                .iter()
                .map(|b| &b.page)
                .chain(&route.packs)
                .find(|p| p.pin(staged.arena) == *pin)
                .ok_or("recovery-page")?;
            need(new_pages.insert(page.id), "recovery-duplicate")?;
        } else {
            return Err("recovery-route");
        }
    }
    need(!new_pages.is_empty(), "recovery-set")?;
    let rules = selected_rules.ok_or("recovery-rule")?;
    let mut checked = BTreeSet::new();
    for edge in rules.rules {
        if new_pages.contains(&edge.dest) && checked.insert(edge.source) {
            let (source, _) = route.page_ref(edge.source).ok_or("rule-source")?;
            verify_recovery_file(store, staged.arena, &source.pin(staged.arena), m)?;
        }
    }
    for (ordinal, seal) in &staged.tape {
        let mut record = [0u8; ANSWER];
        let mut read_seal = [0u8; SEAL];
        read_at_file(
            &tape_path(&store.dir),
            (ordinal - 1) * ANSWER as u64,
            &mut record,
        )
        .map_err(|_| "miss-tape")?;
        read_at_file(
            &seal_path(&store.dir),
            (ordinal - 1) * SEAL as u64,
            &mut read_seal,
        )
        .map_err(|_| "miss-tape-seal")?;
        m.recovery_read_bytes += (ANSWER + SEAL) as u64;
        need(read_seal == *seal, "tape-seal")?;
        need(tape_seal(*ordinal, &record) == *seal, "tape-seal")?;
        need(store.gate.tape_pin(*ordinal) == Some(*seal), "tape-pin")?;
        Answer::decode(&record)?;
    }
    for pin in &staged.old_files {
        if io(store.path(pin).try_exists(), "stat old")? {
            store.retire_pin(pin, m)?;
        }
    }
    store.gate.finish_clean();
    m.recovery_validations += 1;
    Ok(Recovery::ValidatedAfter)
}
