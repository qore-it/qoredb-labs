//! Independent digest placement: routing the sealed prefix into a fresh pool
//! must leave exactly three identical copies in the three assigned slots, count
//! one successful ordinary fetch once, and keep every answer exact.
use super::super::super::status as tier_status;
use super::{Fixture, Host, Result, Run, ensure, evidence, fixture, status};
use std::path::Path;

pub(super) struct Built {
    pub root: String,
    pub pool: String,
    pub facts: Placement,
}

pub(super) struct Placement {
    pub slots: u64,
    pub copies: u64,
    pub exact: u64,
    pub siblings: u64,
    pub created: u64,
    pub reused: u64,
    pub written: u64,
    pub readback: u64,
    pub first: u64,
    pub read_once: u64,
    pub lookups: u64,
    pub answers: u64,
    pub audit_transactions: u64,
    pub audit_events: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Built> {
    let root = fixture::store_copy(run, &f.base, "pool-route-store")?;
    let pool = fixture::pool(run, "pool-route-copies")?;
    let policy = fixture::policy(evidence::FAST_MS);
    let server = Host::pooled(
        run,
        &root,
        f.store,
        Path::new(&pool),
        &policy,
        "pool-route.log",
    )?;
    ensure(
        server.ready().tier_pool == Some(true),
        "readiness did not echo the pool",
    )?;
    let mut peer = server.connect()?;
    let routed = tier_status::Status::wait(&mut peer, f.store, Some(policy), evidence::SEALED)?;
    ensure(
        routed.moves == evidence::SEALED_RANGES
            && routed.moved_transactions == evidence::SEALED
            && !routed.pending,
        "the pool did not route the whole sealed prefix once",
    )?;
    let status = fixture::wait_copied(&mut peer, f.store)?;
    status.whole()?;
    ensure(
        status.external_through == evidence::SEALED
            && status.external_ranges == evidence::SEALED_RANGES
            && status.external_bytes == f.inventory.object_bytes,
        "the pool prefix is not the routed sealed prefix",
    )?;
    let placement = fixture::verify(f, &pool)?;

    let at = evidence::FIRST;
    let probe = fixture::point(f, at, &fixture::entity(at));
    let expected = f.history.expected(&probe)?;
    let reads = status::Status::read(&mut peer)?;
    let tier = tier_status::Status::read(&mut peer)?;
    let charged = fixture::status(&mut peer, f.store)?;
    ensure(
        peer.rpc(probe)? == expected,
        "the first routed point differs from replay",
    )?;
    let fetched = status::Status::read(&mut peer)?;
    fetched.bound(f.store, crate::bench_server::protocol::TIER_READ_WHOLE)?;
    let counted = tier_status::Status::read(&mut peer)?;
    let copies = fixture::status(&mut peer, f.store)?;
    let first = fixture::size(f, 0);
    ensure(
        fetched.whole_reads == reads.whole_reads + 1
            && fetched.whole_bytes == reads.whole_bytes + first
            && fetched.frame_reads == reads.frame_reads
            && counted.object_reads == tier.object_reads + 1
            && counted.object_read_bytes == tier.object_read_bytes + first
            && copies.verified_reads == charged.verified_reads + 1
            && copies.read_attempts == charged.read_attempts + 1
            && copies.read_bytes == charged.read_bytes + first
            && copies.rejected_bytes == charged.rejected_bytes
            && copies.missing == charged.missing
            && copies.corrupt == charged.corrupt
            && copies.failovers == charged.failovers,
        "one successful pool fetch was not counted once",
    )?;

    let answers = f.history.capture(&mut peer)?;
    let lookups = fixture::status(&mut peer, f.store)?
        .verified_reads
        .checked_sub(copies.verified_reads)
        .ok_or_else(|| super::invalid("pool reads rewound"))?;
    ensure(
        answers.len() == 27 && (1..=1024).contains(&lookups),
        "the routed pool did not exercise the matched answer set",
    )?;
    server.finish(run)?;
    let audit = fixture::audit(run, &root, &pool)?;
    Ok(Built {
        root,
        pool,
        facts: Placement {
            slots: placement.slots,
            copies: placement.copies,
            exact: placement.exact,
            siblings: placement.siblings,
            created: status.created,
            reused: status.reused,
            written: status.written_bytes,
            readback: status.readback_bytes,
            first,
            read_once: 1,
            lookups,
            answers: answers.len() as u64,
            audit_transactions: audit.0,
            audit_events: audit.1,
        },
    })
}
