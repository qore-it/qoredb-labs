//! A paused auto bind still activates the cache but touches no durable proof.
use super::shared::{cache, expect, point, proof_free};
use super::{Fixture, Result, Run, ensure, status};
use crate::bench_server::protocol::{TIER_READ_AUTO, Tier};
use crate::check_store::tier as evidence;
use std::path::Path;

fn paused() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let (root, dir) = proof_free(run, f, "tiercache-paused")?;
    let before_files = super::files::inventory(Path::new(&dir))?;
    let server = super::Host::tiered_cache(
        run,
        &root,
        f.store,
        Path::new(&dir),
        paused(),
        Some(300),
        "cache-paused.log",
    )?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_AUTO)
            && server.ready().tier_cache_bytes == Some(300),
        "a paused auto bind did not echo its mode and budget",
    )?;
    let mut peer = server.connect()?;
    let idle = status::Status::read(&mut peer)?;
    idle.bound(f.store, TIER_READ_AUTO)?;
    ensure(
        idle.external_through == evidence::SEALED
            && idle.through == 0
            && idle.ranges == 0
            && idle.proof_bytes == 0
            && !idle.pending
            && idle.built_ranges == 0,
        "a paused auto bind built or extended durable proofs",
    )?;

    let cut = f.history.view.cut(3);
    expect(&mut peer, f, point(&cut, "a"))?;
    expect(&mut peer, f, point(&cut, "b"))?;
    let active = cache(&mut peer, f.store)?;
    ensure(
        active.misses == 1
            && active.admissions == 1
            && active.hits == 1
            && active.resident_bytes == 224
            && active.saved_bytes > 0,
        "a paused bind did not serve a cold miss and a same-range hit",
    )?;
    let reads = status::Status::read(&mut peer)?;
    ensure(
        reads.through == 0
            && reads.ranges == 0
            && reads.proof_bytes == 0
            && !reads.pending
            && reads.built_transactions == 0
            && reads.backfill_bytes == 0
            && reads.whole_reads == 1
            && reads.frame_reads == 1
            && reads.durable() == idle.durable(),
        "a paused cache read changed durable coverage",
    )?;
    server.finish(run)?;

    let after_files = super::files::inventory(Path::new(&dir))?;
    ensure(
        after_files.count() == evidence::SEALED_RANGES
            && after_files.names == before_files.names
            && after_files.bytes == before_files.bytes,
        "a paused cache read moved or rewrote external files",
    )?;
    let durable = status::durable(run, &root, &dir)?;
    ensure(
        durable == idle.durable(),
        "a paused cache read left a durable proof prefix",
    )
}
