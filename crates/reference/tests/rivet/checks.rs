//! Ordinary 107-decision Rivet trial, admission, interruption and hazard checks.
use super::audit;
use super::codec::{self, Capsule, map_name};
use super::format::{self, Result, Root, need};
use super::gate::Interrupt;
use super::lookup::Home;
use super::store::{self, Kind, Meter};
use super::trial::Trial;
use super::verify::{self, LookupChecks, ReleaseChecks};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Checks {
    pub front_capacity: usize,
    pub admission_eight: bool,
    pub admission_ninth_refused: bool,
    pub front_full_refused: bool,
    pub retry_no_write: bool,
    pub changed_intent_refused: bool,
    pub denied_write: bool,
    pub revoked_inflight_refused: bool,
    pub interrupted_before_refused: bool,
    pub abandoned_files_before: u64,
    pub interrupted_after_refused: bool,
    pub after_selector_reopen_matched: bool,
    pub stale_install_refused: bool,
    pub old_pin_stale_refused: bool,
    pub read_only_52_unchanged_heads: bool,
    pub shared_scope_suffixes: u64,
    pub unaffected_withheld_update: bool,
    pub unaffected_link_unchanged: bool,
    pub unaffected_pages: u64,
    pub unaffected_page_reads: u64,
    pub unaffected_page_writes: u64,
    pub safe_retirement: bool,
    pub retired_page_removed: bool,
    pub retired_files: u64,
    pub tape_prefix_preserved: bool,
    pub correction_slots_preserved: bool,
    pub reopen_matches: bool,
    pub lookups: LookupChecks,
    pub release: ReleaseChecks,
    pub audit: audit::Summary,
    pub audit_oracle: Meter,
    pub movement_oracle: Meter,
    pub movement_rechecks: u64,
    pub recovered_files: u64,
}

fn err<T>(result: Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

fn tape_bytes(cold: &Path, root: &Root, m: &mut Meter) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for link in &root.tape {
        out.extend_from_slice(&store::read_blob_at(cold, *link, Kind::Tape, m, None)?);
    }
    Ok(out)
}

pub fn correction_slots(
    cold: &Path,
    root: &Root,
    m: &mut Meter,
) -> Result<BTreeMap<(u64, usize), u64>> {
    let mut out = BTreeMap::new();
    for desc in &root.corrections {
        let raw = store::read_blob_at(cold, desc.link, Kind::Correction, m, None)?;
        let bytes: &[u8; format::CORRECTION_BYTES] =
            raw.as_slice().try_into().map_err(|_| "correction width")?;
        let corr = format::Correction::decode(bytes)?;
        for slot in 0..format::CORRECTION_SLOTS {
            if corr.present(slot) {
                out.insert((desc.sector, slot), corr.halves[slot]);
            }
        }
    }
    Ok(out)
}

fn shared_scope_pairs(ordered: &[Capsule]) -> u64 {
    let mut count = 0u64;
    for a in ordered.iter().filter(|cap| cap.scope == 1) {
        for b in ordered.iter().filter(|cap| cap.scope == 2) {
            if a.name[9..16] == b.name[9..16] {
                count += 1;
            }
        }
    }
    count
}

fn feed_heads(rows: &[Capsule]) -> (u64, u64) {
    let head = |scope| {
        rows.iter()
            .filter(|row| row.scope == scope)
            .map(|row| u64::from_le_bytes(row.origin[16..24].try_into().unwrap()))
            .max()
            .unwrap()
    };
    (head(1), head(2))
}

pub fn ordinary(cold: &Path, ordered: &[Capsule], heads: (u64, u64)) -> Result<(Trial, Checks)> {
    need(
        codec::SECTOR == format::PAGE && codec::FRONT == format::FRONT,
        "shoal constants",
    )?;
    let probe = ordered[0];
    let shoal_page = codec::Page::new(
        codec::shard(&probe.name),
        vec![(probe.name, probe.position)],
    )?;
    let raw_page = shoal_page.encode()?;
    let decoded_page = codec::Page::decode(&raw_page)?;
    need(
        decoded_page.find(&probe.name) == Some(probe.position),
        "shoal page control",
    )?;
    for capsule in ordered {
        need(
            codec::Capsule::decode(&capsule.encode())? == *capsule,
            "fixture capsule",
        )?;
    }
    let mut trial = Trial::create(cold, 36, 16)?;
    let mut checks = Checks {
        front_capacity: format::FRONT,
        ..Checks::default()
    };
    checks.admission_eight = format::admit_positions(0, 0, 8) == Ok(8);
    err(format::admit_positions(0, 0, 9), "ninth");
    checks.admission_ninth_refused = true;

    for cap in &ordered[..8] {
        trial.append(*cap)?;
    }
    let writes = (
        trial.meter.blob_writes,
        trial.meter.home_write,
        trial.meter.metadata_write_bytes,
    );
    err(trial.append(ordered[8]), "front full");
    checks.front_full_refused = writes
        == (
            trial.meter.blob_writes,
            trial.meter.home_write,
            trial.meter.metadata_write_bytes,
        );
    assert_eq!(trial.append(ordered[7]), Ok(8));
    checks.retry_no_write = writes
        == (
            trial.meter.blob_writes,
            trial.meter.home_write,
            trial.meter.metadata_write_bytes,
        );
    let mut changed = ordered[7];
    changed.intent[0] ^= 1;
    err(trial.append(changed), "intent");
    checks.changed_intent_refused = writes
        == (
            trial.meter.blob_writes,
            trial.meter.home_write,
            trial.meter.metadata_write_bytes,
        );

    let home = Home::open(cold, &trial.gate, &mut trial.meter)?;
    let pending = home.resolve_forward(
        &trial.gate,
        ordered[0].scope,
        &ordered[0].name,
        &mut trial.meter,
    )?;
    let reverse = home.resolve_ordinal(&trial.gate, 1, &mut trial.meter)?;
    trial.gate.permit(false)?;
    err(trial.append(ordered[8]), "denied");
    checks.denied_write = writes
        == (
            trial.meter.blob_writes,
            trial.meter.home_write,
            trial.meter.metadata_write_bytes,
        );
    trial.gate.permit(true)?;
    err(
        home.resolve_ordinal(&trial.gate, 1, &mut trial.meter),
        "stale-root",
    );
    err(
        pending.finish(&trial.gate, cold, None, &mut trial.meter),
        "stale",
    );
    err(
        reverse.finish(&trial.gate, cold, None, &mut trial.meter),
        "stale",
    );
    checks.revoked_inflight_refused = true;
    trial.settle()?;

    let before_interrupt = trial.root.clone();
    let abandoned_before = trial.meter.abandoned_files;
    err(
        trial.append_with(ordered[8], Interrupt::BeforeSelector),
        "interrupted-before-selector",
    );
    need(trial.root == before_interrupt, "before-selector root")?;
    trial.authorize()?;
    checks.interrupted_before_refused = true;
    checks.abandoned_files_before = trial.meter.abandoned_files - abandoned_before;
    let proposal = trial.build_append_plan(&ordered[8])?;
    trial.publish_plan(proposal.clone(), Interrupt::None)?;
    err(trial.publish_plan(proposal, Interrupt::None), "old-owner");
    checks.stale_install_refused = true;

    let old_home = Home::open(cold, &trial.gate, &mut trial.meter)?;
    let old_pending = old_home.resolve_forward(
        &trial.gate,
        ordered[8].scope,
        &ordered[8].name,
        &mut trial.meter,
    )?;
    err(
        trial.append_with(ordered[9], Interrupt::AfterSelector),
        "interrupted-after-selector",
    );
    checks.interrupted_after_refused = true;
    err(
        old_pending.finish(&trial.gate, cold, None, &mut trial.meter),
        "stale",
    );
    err(
        old_home.resolve_forward(
            &trial.gate,
            ordered[0].scope,
            &ordered[0].name,
            &mut trial.meter,
        ),
        "stale-root",
    );
    checks.old_pin_stale_refused = true;
    err(trial.append(ordered[10]), "retirement pending");
    let selected = trial.root.clone();
    let before_cleanup = trial.meter.retired_files;
    trial = trial.reopen()?;
    checks.recovered_files = trial.meter.retired_files - before_cleanup;
    need(
        checks.recovered_files > 0 && !trial.gate.pending(),
        "cleanup",
    )?;
    checks.after_selector_reopen_matched = selected == trial.root && trial.coverage() == 10;
    let writes = trial.meter.blob_writes;
    need(
        trial.append(ordered[9])? == 10 && writes == trial.meter.blob_writes,
        "lost reply",
    )?;

    let mut index = 10usize;
    let mut prefix = tape_bytes(cold, &trial.root, &mut checks.movement_oracle)?;
    let mut corrected = correction_slots(cold, &trial.root, &mut checks.movement_oracle)?;
    let mut withheld_done = false;
    let mut row52_ok = false;
    while index < ordered.len() {
        let cap = ordered[index];
        let relocations = trial.meter.relocations;
        if index == 51 {
            let home52 = Home::open(cold, &trial.gate, &mut trial.meter)?;
            let old_miss =
                home52.resolve_forward(&trial.gate, cap.scope, &cap.name, &mut trial.meter)?;
            let miss =
                home52.resolve_forward(&trial.gate, cap.scope, &cap.name, &mut trial.meter)?;
            need(
                miss.finish(&trial.gate, cold, None, &mut trial.meter)?
                    .is_none(),
                "expected miss",
            )?;
            trial.append(cap)?;
            need(
                feed_heads(&ordered[..51]) == heads && feed_heads(&ordered[..52]) == heads,
                "event heads",
            )?;
            err(
                old_miss.finish(&trial.gate, cold, None, &mut trial.meter),
                "stale",
            );
            let fresh = Home::open(cold, &trial.gate, &mut trial.meter)?;
            let hit = fresh
                .resolve_forward(&trial.gate, cap.scope, &cap.name, &mut trial.meter)?
                .finish(&trial.gate, cold, Some(&cap.intent_hex()), &mut trial.meter)?
                .ok_or("missing 52")?;
            row52_ok = hit.position == 52
                && cap.name == map_name("rq/0036", false)?
                && cap.events == 0
                && cap.conflict == [0; 5];
        } else if !withheld_done && index >= 80 {
            let page = trial
                .root
                .pages
                .iter()
                .copied()
                .find(|page| page.owner.scope == cap.scope && page.owner.side == 1);
            if let Some(page) = page {
                let path = store::blob_path(cold, page.link.file);
                let original = fs::read(&path).map_err(|_| "page backup")?;
                let left = format::endpoint(cap.scope, 0, &cap.name)?;
                let old_left = trial.root.page(left).map(|desc| desc.link);
                trial.withhold(page.link.file);
                let away = path.with_extension("unavailable");
                fs::rename(&path, &away).map_err(|_| "withhold")?;
                let before_reads = trial.meter.page_reads + trial.meter.validation_page_reads;
                let before_writes = trial.meter.page_writes;
                let pages = trial.root.pages.len() as u64;
                trial.append(cap)?;
                checks.unaffected_page_reads =
                    trial.meter.page_reads + trial.meter.validation_page_reads - before_reads;
                checks.unaffected_page_writes = trial.meter.page_writes - before_writes;
                checks.unaffected_pages = pages;
                trial.release(page.link.file);
                fs::rename(&away, &path).map_err(|_| "return")?;
                checks.unaffected_link_unchanged =
                    trial.root.page(page.owner).map(|desc| desc.link) == Some(page.link);
                checks.unaffected_withheld_update =
                    checks.unaffected_link_unchanged && checks.unaffected_page_reads < pages;
                checks.retired_page_removed = old_left.is_some_and(|link| {
                    link.file != page.link.file && !store::blob_path(cold, link.file).exists()
                });
                need(
                    fs::read(&path).map_err(|_| "page restore")? == original,
                    "unaffected bytes",
                )?;
                withheld_done = true;
            } else {
                trial.append(cap)?;
            }
        } else {
            trial.append(cap)?;
        }
        let after = tape_bytes(cold, &trial.root, &mut checks.movement_oracle)?;
        let used = index * format::TAPE_BYTES;
        need(after[..used] == prefix[..used], "tape prefix changed")?;
        prefix = after;
        let slots = correction_slots(cold, &trial.root, &mut checks.movement_oracle)?;
        need(
            corrected.iter().all(|(k, v)| slots.get(k) == Some(v)),
            "correction changed",
        )?;
        corrected = slots;
        if trial.meter.relocations > relocations {
            checks.movement_rechecks += verify::recheck(
                cold,
                &trial.gate,
                &ordered[..=index],
                &mut checks.movement_oracle,
            )?;
        }
        if trial.root.front.len() == format::FRONT {
            trial.settle()?;
        }
        index += 1;
    }
    if !trial.root.front.is_empty() {
        trial.settle()?;
    }
    need(
        trial.coverage() == ordered.len() as u64,
        "ordinary coverage",
    )?;

    checks.read_only_52_unchanged_heads = row52_ok && heads == (32, 20);
    checks.shared_scope_suffixes = shared_scope_pairs(ordered);
    checks.tape_prefix_preserved = checks.movement_rechecks > 0;
    checks.correction_slots_preserved = !corrected.is_empty();
    checks.retired_files = trial.meter.retired_files;
    checks.safe_retirement = trial.meter.retired_files > 0
        && trial.meter.retired_bytes > 0
        && checks.retired_page_removed;

    let selected = trial.root.clone();
    trial = trial.reopen()?;
    checks.reopen_matches = selected == trial.root && trial.root.through == ordered.len() as u64;
    let home_check = Home::open(cold, &trial.gate, &mut trial.meter)?;
    need(
        home_check.coverage() == ordered.len() as u64
            && home_check.through() == ordered.len() as u64,
        "home coverage",
    )?;

    checks.lookups = verify::both_orders(cold, &trial.gate, ordered, &mut trial.meter)?;
    let mut oracle = Meter::default();
    checks.audit = audit::validate(cold, &trial.root, ordered, &mut oracle)?;
    checks.audit_oracle = oracle;
    checks.release = verify::selected_file_hazards(cold, &mut trial, ordered)?;
    need(
        checks.shared_scope_suffixes == 16 && checks.abandoned_files_before == 2,
        "fixture counts",
    )?;
    for record in [
        serde_json::to_value(&checks).unwrap(),
        serde_json::to_value(&checks.release).unwrap(),
    ] {
        for (key, value) in record.as_object().unwrap() {
            assert_ne!(value.as_bool(), Some(false), "failed check {key}");
        }
    }
    need(
        trial.meter.blob_writes
            == trial.meter.abandoned_files
                + trial.meter.retired_files
                + super::plan::referenced(&trial.root).len() as u64,
        "orphan charge",
    )?;
    Ok((trial, checks))
}
