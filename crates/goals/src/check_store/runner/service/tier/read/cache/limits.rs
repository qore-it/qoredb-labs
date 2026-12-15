//! A budget below one range and a one-position range both bypass the cache.
use super::shared::{cache, open, proof_free, range_bytes, singleton};
use super::{Fixture, Result, Run, ensure, status};
use crate::bench_server::protocol::TIER_READ_AUTO;
use serde_json::json;

pub(super) struct Limits {
    pub oversized: u64,
    pub singletons: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Limits> {
    let (root, dir) = proof_free(run, f, "tiercache-limit")?;
    let server = open(run, &root, f.store, &dir, Some(100), "cache-limit.log")?;
    ensure(
        server.ready().tier_cache_bytes == Some(100),
        "readiness did not echo the undersized budget",
    )?;
    let mut peer = server.connect()?;
    let idle = cache(&mut peer, f.store)?;
    ensure(
        idle.budget_bytes == 100 && idle.protected_limit == 75,
        "the undersized budget arithmetic is wrong",
    )?;
    let cut = f.history.view.cut(3);
    super::shared::expect(&mut peer, f, super::shared::point(&cut, "a"))?;
    super::shared::expect(&mut peer, f, super::shared::point(&cut, "b"))?;
    let oversized = cache(&mut peer, f.store)?;
    ensure(
        oversized.misses == 2
            && oversized.oversized == 2
            && oversized.admissions == 0
            && oversized.hits == 0
            && oversized.resident_bytes == 0
            && oversized.saved_bytes == 0,
        "a range larger than the budget was admitted or counted as a hit",
    )?;
    let reads = status::Status::read(&mut peer)?;
    ensure(
        reads.whole_reads == 2
            && reads.whole_bytes == range_bytes(f, 1) * 2
            && reads.frame_reads == 0
            && reads.mode == TIER_READ_AUTO,
        "an oversized miss did not fetch its whole object once",
    )?;
    server.finish(run)?;

    let tiny = singleton(run)?;
    let server = open(
        run,
        &tiny.root,
        tiny.store,
        &tiny.dir,
        Some(448),
        "cache-singleton.log",
    )?;
    let mut peer = server.connect()?;
    let idle = cache(&mut peer, tiny.store)?;
    ensure(
        idle.budget_bytes == 448 && idle.protected_limit == 336 && idle.resident_bytes == 0,
        "the singleton probe did not start empty at a one-range budget",
    )?;
    let cut = tiny.history.view.cut(1);
    let probe = json!({"op":"point","cut":cut,"entity":"/tiercache1/a","selector":"latest"});
    for _ in 0..2 {
        let expected = tiny.history.expected(&probe)?;
        ensure(
            peer.rpc(probe.clone())? == expected,
            "the singleton point differs from replay",
        )?;
    }
    let singletons = cache(&mut peer, tiny.store)?;
    ensure(
        singletons.misses == 2
            && singletons.singletons == 2
            && singletons.admissions == 0
            && singletons.resident_ranges == 0
            && singletons.saved_bytes == 0
            && tiny.frame_bytes < tiny.object_bytes,
        "a one-position range was cached",
    )?;
    let reads = status::Status::read(&mut peer)?;
    ensure(
        reads.whole_reads == 2
            && reads.whole_bytes == tiny.object_bytes * 2
            && reads.frame_reads == 0,
        "a singleton read did not fetch its whole object",
    )?;
    server.finish(run)?;
    Ok(Limits {
        oversized: oversized.oversized,
        singletons: singletons.singletons,
    })
}
