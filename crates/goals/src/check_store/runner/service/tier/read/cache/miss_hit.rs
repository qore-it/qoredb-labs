//! One cold miss, then two hits on other positions of the same immutable range.
use super::shared::{cache, cold, expect, frame_bytes, open, point, proof_free, range_bytes};
use super::{Fixture, Result, Run, ensure, status};
use crate::bench_server::protocol::TIER_READ_AUTO;

pub(super) struct Hits {
    pub misses: u64,
    pub admissions: u64,
    pub whole_bytes: u64,
    pub hits: u64,
    pub frame_bytes: u64,
    pub saved_bytes: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Hits> {
    let (root, dir) = proof_free(run, f, "tiercache-hit")?;
    let server = open(run, &root, f.store, &dir, Some(300), "cache-hit.log")?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_AUTO)
            && server.ready().tier_cache_bytes == Some(300),
        "readiness did not echo the auto mode and budget",
    )?;
    let mut peer = server.connect()?;
    let before = status::Status::read(&mut peer)?;
    before.bound(f.store, TIER_READ_AUTO)?;
    ensure(
        before.external_through == crate::check_store::tier::SEALED
            && before.external_ranges == crate::check_store::tier::SEALED_RANGES
            && before.through == 0
            && before.ranges == 0
            && !before.pending
            && before.built_transactions == 0,
        "auto started with durable proofs or missing external history",
    )?;
    let idle = cache(&mut peer, f.store)?;
    ensure(
        idle.budget_bytes == 300
            && idle.protected_limit == 225
            && idle.entry_limit == 8192
            && cold(&idle),
        "the cold cache did not start empty at the requested budget",
    )?;

    let cut = f.history.view.cut(3);
    expect(&mut peer, f, point(&cut, "a"))?;
    let missed = cache(&mut peer, f.store)?;
    ensure(
        missed.misses == 1
            && missed.admissions == 1
            && missed.hits == 0
            && missed.evictions == 0
            && missed.resident_ranges == 1
            && missed.resident_bytes == 224
            && missed.protected_ranges == 0,
        "the unproved sparse read was not one cold admission of one 3-position range",
    )?;
    let charged = status::Status::read(&mut peer)?;
    ensure(
        charged.whole_reads == 1
            && charged.whole_bytes == range_bytes(f, 1)
            && charged.frame_reads == 0
            && charged.durable() == before.durable(),
        "the cold miss did not fetch exactly one whole range",
    )?;

    let second = frame_bytes(f, 2);
    expect(&mut peer, f, point(&cut, "b"))?;
    let hit1 = cache(&mut peer, f.store)?;
    let first = status::Status::read(&mut peer)?;
    ensure(
        first.frame_reads == 1
            && first.frame_bytes == second
            && first.whole_bytes == charged.whole_bytes
            && hit1.hits == 1
            && hit1.promotions == 1
            && hit1.demotions == 0
            && hit1.resident_ranges == 1
            && hit1.protected_ranges == 1
            && hit1.protected_bytes == 224
            && hit1.saved_bytes == range_bytes(f, 1) - second,
        "the first same-range hit did not verify one selected frame and promote",
    )?;
    ensure(
        hit1.misses == 1 && hit1.admissions == 1 && hit1.evictions == 0,
        "a hit changed admission state",
    )?;

    let third = frame_bytes(f, 3);
    expect(&mut peer, f, point(&cut, "c"))?;
    let hit2 = cache(&mut peer, f.store)?;
    let saved = range_bytes(f, 1) * 2 - second - third;
    ensure(
        hit2.hits == 2
            && hit2.misses == 1
            && hit2.admissions == 1
            && hit2.evictions == 0
            && hit2.build_us == missed.build_us
            && hit2.promotions == 1
            && hit2.demotions == 0
            && hit2.resident_ranges == 1
            && hit2.protected_ranges == 1
            && hit2.saved_bytes == saved,
        "the refreshed protected entry did not save exactly two ranges minus two frames",
    )?;
    let after = status::Status::read(&mut peer)?;
    ensure(
        after.frame_reads == 2
            && after.frame_bytes == second + third
            && after.whole_reads == 1
            && after.whole_bytes == range_bytes(f, 1)
            && after.durable() == before.durable(),
        "the two hits were not charged as two selected frames",
    )?;
    status::accounting(&mut peer)?;
    server.finish(run)?;
    Ok(Hits {
        misses: missed.misses,
        admissions: missed.admissions,
        whole_bytes: charged.whole_bytes,
        hits: hit2.hits,
        frame_bytes: after.frame_bytes,
        saved_bytes: hit2.saved_bytes,
    })
}
