//! A warmed selected frame is still verified; damage fails closed and fences.
use super::shared::Facts;
use super::shared::{cache, expect, frame_bytes, open, point, proof_free, range_bytes};
use super::{Fixture, Result, Run, ensure};
use crate::check_store::tier as evidence;
use crate::check_store::tier_cache::Observation;
use qoredb_goals::GoalError;
use std::path::Path;

const FRAME_CHANGED: &str = "service error corrupt: corrupt store: tier frame checksum mismatch";

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, facts: &Facts) -> Result<Observation> {
    let (root, dir) = proof_free(run, f, "tiercache-damage")?;
    let server = open(run, &root, f.store, &dir, Some(300), "cache-damage.log")?;
    let mut peer = server.connect()?;
    let cut = f.history.view.cut(3);
    expect(&mut peer, f, point(&cut, "a"))?;
    expect(&mut peer, f, point(&cut, "b"))?;
    let warm = cache(&mut peer, f.store)?;
    ensure(
        warm.hits == 1 && warm.misses == 1 && warm.protected_ranges == 1,
        "the damage probe did not warm one protected range",
    )?;

    let (name, _) = &f.inventory.objects[0];
    let path = Path::new(&dir).join(name);
    let mut bytes = std::fs::read(&path)?;
    ensure(
        bytes.len() as u64 == range_bytes(f, 1),
        "the warmed object changed size",
    )?;
    let at = frame_bytes(f, 1) + frame_bytes(f, 2) / 2;
    bytes[at as usize] ^= 0xff;
    std::fs::write(&path, bytes)?;
    let error = peer
        .rpc(point(&cut, "b"))
        .err()
        .ok_or_else(|| GoalError::Invalid("a stale cache entry served changed bytes".into()))?;
    ensure(
        error.to_string().contains(FRAME_CHANGED),
        &format!("unexpected warmed-frame refusal: {error}"),
    )?;
    drop(peer);
    server.expect_fenced(run)?;

    let observation = Observation {
        rows: evidence::ROWS as u64,
        budget_bytes: warm.budget_bytes,
        protected_limit: warm.protected_limit,
        entry_limit: warm.entry_limit,
        cold_misses: facts.hits.misses,
        cold_admissions: facts.hits.admissions,
        cold_whole_bytes: facts.hits.whole_bytes,
        hits: facts.hits.hits,
        hit_frame_bytes: facts.hits.frame_bytes,
        saved_bytes: facts.hits.saved_bytes,
        evictions: facts.eviction.evictions,
        promotions: facts.eviction.promotions,
        demotions: facts.eviction.demotions,
        resident_ranges: facts.eviction.resident_ranges,
        resident_bytes: facts.eviction.resident_bytes,
        protected_ranges: facts.eviction.protected_ranges,
        protected_bytes: facts.eviction.protected_bytes,
        oversized: facts.limits.oversized,
        singletons: facts.limits.singletons,
        races: warm.races,
        isolation_reads: facts.isolation.reads,
        isolation_events: facts.isolation.events,
        restart_misses: facts.restart.misses,
        restart_hits: facts.restart.hits,
        durable_unchanged: facts.restart.durable_unchanged,
        durable_proof_bytes: facts.restart.durable_proof_bytes,
        durable_hits: facts.restart.durable_hits,
        durable_misses: facts.restart.durable_misses,
        damaged_refusals: 1,
        fenced: 1,
    };
    crate::check_store::tier_cache::validate(true, Some(observation))?;
    Ok(observation)
}
