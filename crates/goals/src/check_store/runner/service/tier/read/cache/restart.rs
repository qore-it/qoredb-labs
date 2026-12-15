//! Restart clears the cache; durable proofs win and never enter it.
use super::shared::{cache, cold, expect, frame_bytes, open, point, proof_free, range_bytes};
use super::{Fixture, Result, Run, ensure, status};
use crate::bench_server::protocol::{TIER_READ_AUTO, TIER_READ_WHOLE, accept_tier_read};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::proof_bytes;
use std::path::Path;

pub(super) struct Restart {
    pub misses: u64,
    pub hits: u64,
    pub durable_unchanged: u64,
    pub durable_proof_bytes: u64,
    pub durable_hits: u64,
    pub durable_misses: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    filled: &super::backfill::Filled,
) -> Result<Restart> {
    let (root, dir) = proof_free(run, f, "tiercache-restart")?;
    let server = open(run, &root, f.store, &dir, Some(300), "cache-restart-1.log")?;
    let mut peer = server.connect()?;
    let cut = f.history.view.cut(3);
    expect(&mut peer, f, point(&cut, "a"))?;
    expect(&mut peer, f, point(&cut, "b"))?;
    ensure(
        cache(&mut peer, f.store)?.hits == 1,
        "the first bind did not warm the cache",
    )?;
    server.finish(run)?;

    let server = open(run, &root, f.store, &dir, Some(300), "cache-restart-2.log")?;
    let mut peer = server.connect()?;
    let clears = cache(&mut peer, f.store)?;
    ensure(
        clears.budget_bytes == 300 && clears.protected_limit == 225 && cold(&clears),
        "restart did not clear the cache and its statistics",
    )?;
    expect(&mut peer, f, point(&cut, "b"))?;
    let after = cache(&mut peer, f.store)?;
    let charged = status::Status::read(&mut peer)?;
    ensure(
        after.misses == 1
            && after.admissions == 1
            && after.hits == 0
            && after.resident_ranges == 1
            && charged.whole_reads == 1
            && charged.whole_bytes == range_bytes(f, 2)
            && charged.frame_reads == 0
            && charged.through == 0,
        "the first read after restart was not a cold miss",
    )?;
    server.finish(run)?;

    // Existing durable proofs are the priority and never touch the cache.
    let (root, dir) = super::fresh(run, &filled.root, &filled.dir, "tiercache-durable")?;
    let server = open(run, &root, f.store, &dir, Some(300), "cache-durable.log")?;
    let mut peer = server.connect()?;
    let reads = status::Status::read(&mut peer)?;
    reads.bound(f.store, TIER_READ_AUTO)?;
    ensure(
        reads.through == evidence::SEALED
            && reads.ranges == evidence::SEALED_RANGES
            && reads.proof_bytes
                == proof_bytes(evidence::SEALED_RANGES, evidence::SEALED).unwrap_or(0)
            && !reads.pending
            && cold(&cache(&mut peer, f.store)?),
        "a durable proof prefix did not suppress the cache",
    )?;
    let cut = f.history.view.cut(3);
    expect(&mut peer, f, point(&cut, "a"))?;
    expect(&mut peer, f, point(&cut, "b"))?;
    let served = status::Status::read(&mut peer)?;
    ensure(
        served.frame_reads == 2
            && served.frame_bytes == frame_bytes(f, 1) + frame_bytes(f, 2)
            && served.whole_reads == reads.whole_reads
            && served.durable() == reads.durable(),
        "a durable covered point did not read exactly its stored frame",
    )?;
    let untouched = cache(&mut peer, f.store)?;
    ensure(
        cold(&untouched),
        "durable proofs populated the transient cache",
    )?;
    server.finish(run)?;

    // Without any read flag the old whole path still opens and reports no cache.
    let server = super::Host::tiered(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        &super::shared::auto(),
        "cache-old.log",
    )?;
    ensure(
        accept_tier_read(None, server.ready().tier_read.as_deref())
            && server.ready().tier_cache_bytes.is_none(),
        "a no-flag binding did not accept the old readiness line",
    )?;
    let mut peer = server.connect()?;
    let cache = crate::check_store::tier_cache::Status::parse(peer.tier_cache()?)?;
    ensure(
        cache.store_id == f.store && cache.mode == TIER_READ_WHOLE && cache.budget_bytes == 0,
        "the old whole path reported cache state",
    )?;
    expect(&mut peer, f, point(&cut, "a"))?;
    server.finish(run)?;

    Ok(Restart {
        misses: after.misses,
        hits: after.hits,
        durable_unchanged: 1,
        durable_proof_bytes: reads.proof_bytes,
        durable_hits: untouched.hits,
        durable_misses: untouched.misses,
    })
}
