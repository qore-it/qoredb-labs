//! Live coded placement from the same sealed catalog: the shards must match the
//! legacy seed, one whole fetch reads exactly two pieces, and switching the
//! binding back to the legacy directory answers identically.
use super::seed::Seeded;
use super::{Fixture, Host, Result, Run, ensure, evidence, fixture, tier_code};
use std::path::Path;

pub(super) struct Health {
    pub root: String,
    pub dir: String,
    pub created: u64,
    pub reused: u64,
    pub written: u64,
    pub readback: u64,
    pub shards: u64,
    pub exact: u64,
    pub first: u64,
    pub first_shard: u64,
    pub read: [u64; 8],
    pub read_bytes: u64,
    pub read_shards: u64,
    pub read_pairs: u64,
    pub read_rejections: u64,
    pub answers: u64,
    pub switch_answers: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, seeded: &Seeded) -> Result<Health> {
    let root = fixture::store_copy(run, &f.base, "code-health-store")?;
    let dir = fixture::slots(run, "code-health")?;
    let policy = fixture::policy(evidence::FAST_MS);
    let server = Host::coded(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &policy,
        None,
        "code-health.log",
    )?;
    ensure(
        server.ready().tier_code == Some(true),
        "readiness did not echo the coded binding",
    )?;
    let mut peer = server.connect()?;
    let routed = super::super::super::status::Status::wait(
        &mut peer,
        f.store,
        Some(policy),
        evidence::SEALED,
    )?;
    ensure(
        routed.moves == evidence::SEALED_RANGES
            && routed.moved_transactions == evidence::SEALED
            && !routed.pending,
        "the coded binding did not route the sealed prefix once",
    )?;
    let status = fixture::wait_copied(&mut peer, f.store)?;
    status.whole()?;
    let h: u64 = fixture::shard_bytes(f).iter().sum();
    ensure(
        status.external_through == evidence::SEALED
            && status.external_ranges == evidence::SEALED_RANGES
            && status.external_bytes == f.inventory.object_bytes
            && status.created == seeded.shards
            && status.reused == 0
            && status.written_bytes == h * u64::from(tier_code::ROLES)
            && status.readback_bytes == status.written_bytes,
        "the live coded placement is not the matched legacy seed",
    )?;
    let placement = fixture::verify(f, &dir)?;
    ensure(
        placement.shards == seeded.shards
            && placement.exact == seeded.shards
            && placement.siblings == 0
            && placement.files == seeded.files,
        "the live shards differ from the seeded shards or their placement",
    )?;

    let answers = f.history.capture(&mut peer)?;
    ensure(
        answers.len() == 27,
        "the coded binding did not serve the matched answer set",
    )?;
    server.finish(run)?;

    // A paused rebind charges one measured fetch without background movement.
    let server = fixture::host(run, &root, f, &dir, "code-measure.log")?;
    let mut peer = server.connect()?;
    let before = fixture::status(&mut peer, f.store)?;
    fixture::read_object(&mut peer, f, 0)?;
    let after = fixture::status(&mut peer, f.store)?;
    let name = fixture::names(f)[0].clone();
    let digest = fixture::digest(&name)?;
    let first = fixture::sizes(f)[0];
    let first_shard = tier_code::piece(first);
    let mut spans = [0u64; 8];
    for role in [0u8, 1] {
        spans[usize::from(tier_code::role_slot(&digest, role))] += first_shard;
    }
    let mut delta = [0u64; 8];
    for (slot, (after, before)) in after
        .slot_read_bytes
        .iter()
        .zip(&before.slot_read_bytes)
        .enumerate()
    {
        delta[slot] = after
            .checked_sub(*before)
            .ok_or_else(|| super::invalid("coded slot spans rewound"))?;
    }
    ensure(
        before.shard_reads == 0
            && before.pair_checks == 0
            && before.verified_reads == 0
            && after.verified_reads == 1
            && after.shard_reads == 2
            && after.pair_checks == 1
            && after.pair_rejections == 0
            && after.missing == 0
            && after.invalid_lengths == 0
            && after.read_bytes == 2 * first_shard
            && delta == spans
            && after.slot_span(&digest, 0) == first_shard
            && after.slot_span(&digest, 1) == first_shard
            && after.slot_span(&digest, 2) == 0
            && after.slot_span(&digest, 3) == 0,
        "one healthy coded fetch did not read the first two groups exactly once",
    )?;
    let read_bytes = after.read_bytes;
    server.finish(run)?;

    // The same catalog served from the legacy directory: only the binding changed.
    let switched = Host::tiered(
        run,
        &root,
        f.store,
        Path::new(&f.dir),
        &fixture::paused(),
        "code-switch.log",
    )?;
    let mut peer = switched.connect()?;
    let switched_answers = f.history.capture(&mut peer)?;
    ensure(
        switched_answers.len() == answers.len(),
        "the switched legacy binding changed an answer",
    )?;
    switched.finish(run)?;
    Ok(Health {
        root,
        dir,
        created: status.created,
        reused: status.reused,
        written: status.written_bytes,
        readback: status.readback_bytes,
        shards: placement.shards,
        exact: placement.exact,
        first,
        first_shard,
        read: after.slot_read_bytes,
        read_bytes,
        read_shards: after.shard_reads,
        read_pairs: after.pair_checks,
        read_rejections: after.pair_rejections,
        answers: answers.len() as u64,
        switch_answers: switched_answers.len() as u64,
    })
}
