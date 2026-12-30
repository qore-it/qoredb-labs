//! Oracle comparisons, negatives, evidence release and selected-file hazards.
use super::codec::{Capsule, map_name};
use super::format::{self, Result, Root, digest, need};
use super::gate::Gate;
use super::lookup::{Hit, Home};
use super::store::{self, Meter};
use super::trial::Trial;
use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize)]
pub struct LookupChecks {
    pub forward_hits: u64,
    pub ordinal_hits: u64,
    pub changed_intents_refused: u64,
    pub fresh_negatives: u64,
    pub miss_page_reads: u64,
    pub miss_tape_reads: u64,
    pub miss_correction_reads: u64,
}

fn err<T>(result: Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

fn bind_hit(expect: &Capsule, hit: &Hit) -> Result<()> {
    need(
        hit.position == expect.position && hit.scope == expect.scope && hit.name == expect.name,
        "hit identity",
    )?;
    need(
        hit.tape.scope == expect.scope
            && hit.tape.intent == expect.intent
            && hit.tape.origin == expect.origin
            && hit.tape.events == expect.events
            && hit.tape.base_conflict() == expect.conflict,
        "hit fields",
    )?;
    need(
        hit.tape.chosen == format::half(&expect.name, hit.tape.side())?,
        "hit chosen",
    )?;
    Ok(())
}

fn altered(hex: &str) -> String {
    let mut out = hex.to_string();
    let last = out.pop().unwrap();
    out.push(if last == '0' { '1' } else { '0' });
    out
}

pub fn recheck(cold: &Path, gate: &Gate, ordered: &[Capsule], m: &mut Meter) -> Result<u64> {
    let home = Home::open(cold, gate, m)?;
    need(home.coverage() == ordered.len() as u64, "recheck coverage")?;
    for cap in ordered {
        let by_name = home.resolve_forward(gate, cap.scope, &cap.name, m)?;
        let by_position = home.resolve_ordinal(gate, cap.position, m)?;
        for pending in [by_name, by_position] {
            let hit = pending
                .finish(gate, cold, Some(&cap.intent_hex()), m)?
                .ok_or("recheck missing")?;
            bind_hit(cap, &hit)?;
        }
    }
    Ok(ordered.len() as u64)
}

pub fn both_orders(
    cold: &Path,
    gate: &Gate,
    ordered: &[Capsule],
    m: &mut Meter,
) -> Result<LookupChecks> {
    let home = Home::open(cold, gate, m)?;
    let mut checks = LookupChecks::default();
    for expected in ordered {
        let pending = home.resolve_forward(gate, expected.scope, &expected.name, m)?;
        let hit = pending
            .finish(gate, cold, Some(&expected.intent_hex()), m)?
            .ok_or("missing-forward")?;
        bind_hit(expected, &hit)?;
        checks.forward_hits += 1;

        let pending = home.resolve_ordinal(gate, expected.position, m)?;
        let hit = pending
            .finish(gate, cold, None, m)?
            .ok_or("missing-ordinal")?;
        bind_hit(expected, &hit)?;
        checks.ordinal_hits += 1;

        let pending = home.resolve_forward(gate, expected.scope, &expected.name, m)?;
        let changed = altered(&expected.intent_hex());
        err(pending.finish(gate, cold, Some(&changed), m), "intent");
        checks.changed_intents_refused += 1;
    }

    let before = (m.page_reads, m.tape_reads, m.correction_reads);
    for n in 0..38u32 {
        let id = format!("nb/{n:04}");
        for side in [false, true] {
            let name = map_name(&id, side)?;
            let scope = if side { 2 } else { 1 };
            let pending = home.resolve_forward(gate, scope, &name, m)?;
            let got = pending.finish(gate, cold, None, m)?;
            need(got.is_none(), "fresh negative")?;
            checks.fresh_negatives += 1;
        }
    }
    checks.miss_page_reads = m.page_reads - before.0;
    checks.miss_tape_reads = m.tape_reads - before.1;
    checks.miss_correction_reads = m.correction_reads - before.2;
    need(
        checks.miss_tape_reads == 0 && checks.miss_correction_reads == 0,
        "negative data read",
    )?;
    Ok(checks)
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ReleaseChecks {
    pub damaged_tape_refused: bool,
    pub damaged_correction_refused: bool,
    pub missing_page_refused: bool,
    pub missing_tape_refused: bool,
    pub damaged_root_refused: bool,
    pub damaged_root_release_refused: bool,
    pub changed_tape_release_refused: bool,
    pub rollback_release_refused: bool,
    pub resealed_checksum_refused: bool,
}

fn selected_root_path(trial: &Trial) -> std::path::PathBuf {
    Gate::slot_path(&trial.cold, trial.gate.slot())
}

pub fn selected_file_hazards(
    cold: &Path,
    trial: &mut Trial,
    ordered: &[Capsule],
) -> Result<ReleaseChecks> {
    let mut checks = ReleaseChecks::default();
    let home = Home::open(cold, &trial.gate, &mut trial.meter)?;
    let expected = &ordered[0];

    let tape_link = *trial.root.tape.first().ok_or("no tape")?;
    let tape_path = store::blob_path(cold, tape_link.file);
    let tape_original = fs::read(&tape_path).map_err(|_| "tape backup")?;
    let mut damaged = tape_original.clone();
    damaged[0] ^= 1;
    fs::write(&tape_path, &damaged).map_err(|_| "tape damage")?;
    err(
        home.resolve_forward(
            &trial.gate,
            expected.scope,
            &expected.name,
            &mut trial.meter,
        ),
        "blob digest",
    );
    checks.damaged_tape_refused = true;
    fs::write(&tape_path, &tape_original).map_err(|_| "tape restore")?;

    let pending = home.resolve_forward(
        &trial.gate,
        expected.scope,
        &expected.name,
        &mut trial.meter,
    )?;
    fs::write(&tape_path, &damaged).map_err(|_| "tape damage")?;
    err(
        pending.finish(&trial.gate, cold, None, &mut trial.meter),
        "lost-bytes",
    );
    checks.changed_tape_release_refused = true;
    fs::write(&tape_path, &tape_original).map_err(|_| "tape restore")?;

    {
        let corr = trial
            .root
            .corrections
            .first()
            .ok_or("untested correction")?;
        let corr_path = store::blob_path(cold, corr.link.file);
        let corr_original = fs::read(&corr_path).map_err(|_| "correction backup")?;
        let mut damaged_corr = corr_original.clone();
        damaged_corr[0] ^= 1;
        fs::write(&corr_path, &damaged_corr).map_err(|_| "correction damage")?;
        let slot = format::Correction::decode(corr_original.as_slice().try_into().unwrap())?
            .mask
            .trailing_zeros();
        need(slot < 63, "correction test slot")?;
        let ordinal = corr.sector * format::CORRECTION_SLOTS as u64 + u64::from(slot) + 1;
        err(
            home.resolve_ordinal(&trial.gate, ordinal, &mut trial.meter),
            "blob digest",
        );
        checks.damaged_correction_refused = true;
        let cap = &ordered[ordinal as usize - 1];
        err(
            home.resolve_forward(&trial.gate, cap.scope, &cap.name, &mut trial.meter),
            "blob digest",
        );
        fs::write(&corr_path, &corr_original).map_err(|_| "correction restore")?;
    }

    let pending = home.resolve_ordinal(&trial.gate, expected.position, &mut trial.meter)?;
    let root_path = selected_root_path(trial);
    let root_original = fs::read(&root_path).map_err(|_| "root backup")?;
    let mut damaged_root = root_original.clone();
    damaged_root[0] ^= 1;
    fs::write(&root_path, &damaged_root).map_err(|_| "root damage")?;
    err(
        pending.finish(&trial.gate, cold, None, &mut trial.meter),
        "lost-root",
    );
    checks.damaged_root_release_refused = true;
    fs::write(&root_path, &root_original).map_err(|_| "root restore")?;

    let pending = home.resolve_forward(
        &trial.gate,
        expected.scope,
        &expected.name,
        &mut trial.meter,
    )?;
    let mut bad_root = root_original.clone();
    bad_root[0] ^= 1;
    fs::write(&root_path, &bad_root).map_err(|_| "root damage")?;
    err(
        Home::open(cold, &trial.gate, &mut trial.meter),
        "stale-root",
    );
    err(
        pending.finish(&trial.gate, cold, None, &mut trial.meter),
        "lost-root",
    );
    checks.damaged_root_refused = true;
    fs::write(&root_path, &root_original).map_err(|_| "root restore")?;

    let pending = home.resolve_forward(
        &trial.gate,
        expected.scope,
        &expected.name,
        &mut trial.meter,
    )?;
    let other_slot = Gate::slot_path(cold, !trial.gate.slot());
    let stale_root = fs::read(&other_slot).map_err(|_| "inactive root")?;
    fs::write(&root_path, &stale_root).map_err(|_| "rollback")?;
    err(trial.append(*expected), "lost-root");
    err(
        pending.finish(&trial.gate, cold, None, &mut trial.meter),
        "lost-root",
    );
    checks.rollback_release_refused = true;
    fs::write(&root_path, &root_original).map_err(|_| "root restore")?;

    let page = trial.root.pages.first().ok_or("no page")?;
    let page_path = store::blob_path(cold, page.link.file);
    let page_original = fs::read(&page_path).map_err(|_| "page backup")?;
    let mut resealed = page_original.clone();
    resealed[format::PAGE - 1] ^= 1;
    fs::write(&page_path, &resealed).map_err(|_| "page write")?;
    let mut forged_root = Root::decode(&root_original)?;
    let slot = forged_root
        .pages
        .iter_mut()
        .find(|desc| desc.link.file == page.link.file)
        .ok_or("page desc")?;
    slot.link.digest = digest(&resealed);
    let forged_bytes = forged_root.encode()?;
    fs::write(&root_path, &forged_bytes).map_err(|_| "forged root")?;
    err(
        Home::open(cold, &trial.gate, &mut trial.meter),
        "stale-root",
    );
    checks.resealed_checksum_refused = true;
    fs::write(&page_path, &page_original).map_err(|_| "page restore")?;
    fs::write(&root_path, &root_original).map_err(|_| "root restore")?;

    let page_path_hidden = page_path.with_extension("hidden");
    fs::rename(&page_path, &page_path_hidden).map_err(|_| "page hide")?;
    let missing = map_name("nb/0000", false)?;
    err(
        home.resolve_forward(&trial.gate, 1, &missing, &mut trial.meter),
        "miss-blob",
    );
    let pending = home.resolve_forward(
        &trial.gate,
        expected.scope,
        &expected.name,
        &mut trial.meter,
    );
    err(pending, "miss-blob");
    checks.missing_page_refused = true;
    fs::rename(&page_path_hidden, &page_path).map_err(|_| "page unhide")?;

    let tape_hidden = tape_path.with_extension("hidden");
    fs::rename(&tape_path, &tape_hidden).map_err(|_| "tape hide")?;
    let pending = home.resolve_forward(
        &trial.gate,
        expected.scope,
        &expected.name,
        &mut trial.meter,
    );
    err(pending, "miss-blob");
    checks.missing_tape_refused = true;
    fs::rename(&tape_hidden, &tape_path).map_err(|_| "tape unhide")?;
    Ok(checks)
}
