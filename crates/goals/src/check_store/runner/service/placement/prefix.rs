//! A genuine partial prefix: the routed half is smaller than the sealed head,
//! and the resumed binding writes only the positions sealed after it.
use super::control::Control;
use super::modes::Placed;
use super::{Fixture, Result, Run, answer, ensure, expected, fixture, kept, marks};
use crate::check_store::placement::{self, Policy, Reported};
use std::collections::BTreeMap;

pub(super) struct Partial {
    pub root: String,
    pub dir: String,
    pub report: Reported,
    pub marks: BTreeMap<(u8, String), fixture::Mark>,
    pub answered: u64,
    pub statuses: u64,
}

/// Route the sealed half, seal the rest, then report the smaller routed prefix.
pub(super) fn partial(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Partial> {
    let root = f.growth.clone();
    let dir = fixture::slots(run, "placement-prefix")?;
    let server = fixture::host(
        run,
        &root,
        f,
        &dir,
        &fixture::Launch::policy(fixture::policy()).with(Policy::Balanced.label()),
        "placement-prefix.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some("balanced"),
        "the first coded binding did not take the requested byte balancing",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_routed(&mut peer, f.store, placement::PARTIAL)?;
    server.finish(run)?;
    let marks = marks(&dir)?;
    ensure(
        marks.len() as u64 == 4 * placement::PARTIAL,
        "the routed prefix does not hold four shards per range",
    )?;

    // Seal the remaining positions; the coded prefix stays behind.
    fixture::seal_remaining(run, f, &root, &dir)?;

    let report = fixture::status(run, &root, &dir)?;
    ensure(
        report
            == expected(
                Policy::Balanced,
                f.store,
                placement::RANGES,
                &control.objects[..placement::PARTIAL as usize],
                true,
            )?,
        "the partial placement does not report its exact routed prefix",
    )?;
    ensure(
        report.head == placement::RANGES
            && report.external_through + placement::REMAINING == report.head
            && report.external_ranges == placement::PARTIAL
            && report.durable
            && report.marker_bytes == placement::MARKER_BYTES,
        "the partial prefix is not smaller than the sealed head or lost its marker",
    )?;

    let server = fixture::host(
        run,
        &root,
        f,
        &dir,
        &fixture::Launch::policy(fixture::paused()),
        "placement-prefix-read.log",
    )?;
    let mut peer = server.connect()?;
    ensure(
        fixture::report(&mut peer, f.store)? == report,
        "the paused binding disagrees with the offline prefix",
    )?;
    let mut answered = 0;
    for at in 1..=placement::PARTIAL {
        answer(&mut peer, f, at)?;
        answered += 1;
    }
    server.finish(run)?;
    ensure(
        answered == placement::PARTIAL,
        "the routed prefix did not answer every position it holds",
    )?;
    Ok(Partial {
        root,
        dir,
        report,
        marks,
        answered,
        statuses: 1,
    })
}

/// Resume the same directory: only the later positions may be written.
pub(super) fn growth(
    run: &mut Run<'_>,
    f: &Fixture,
    balanced: &Placed,
    partial: &Partial,
) -> Result<(Reported, u64, u64)> {
    let server = fixture::host(
        run,
        &partial.root,
        f,
        &partial.dir,
        &fixture::Launch::policy(fixture::policy()),
        "placement-growth.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some("balanced"),
        "the resumed binding did not inherit the stored bucket loads",
    )?;
    let mut peer = server.connect()?;
    let report = fixture::wait_routed(&mut peer, f.store, placement::RANGES)?;
    let io = crate::check_store::tier_code::Status::parse(peer.tier_code()?)?;
    let additional = report
        .bucket_bytes
        .iter()
        .zip(partial.report.bucket_bytes)
        .try_fold(0u64, |total, (&after, before)| {
            total.checked_add(after.checked_sub(before)?)
        });
    ensure(
        io.created == 4 * placement::REMAINING
            && io.reused == 0
            && additional.and_then(|n| n.checked_mul(4)) == Some(io.written_bytes)
            && io.readback_bytes == io.written_bytes,
        "resumed transfer did not write only new shards",
    )?;
    let mut answered = 0;
    for at in 1..=placement::RANGES {
        answer(&mut peer, f, at)?;
        answered += 1;
    }
    server.finish(run)?;
    let after = marks(&partial.dir)?;
    let structure = fixture::structure(&partial.dir, f.store, Policy::Balanced)?;
    let uninterrupted = fixture::structure(&balanced.dir, f.store, Policy::Balanced)?;
    ensure(
        structure.transactions == placement::RANGES
            && structure.ranges == placement::RANGES
            && structure.manifest_sha256 == uninterrupted.manifest_sha256
            && structure.code_slots == uninterrupted.code_slots,
        "the resumed placement inventory is not the full history",
    )?;
    ensure(
        report == balanced.report && report != partial.report,
        "the resumed route did not reproduce the uninterrupted assignment",
    )?;
    ensure(
        kept(&partial.marks, &after) && after.len() as u64 == 4 * placement::RANGES,
        "the resumed route rewrote a shard that already verified",
    )?;
    ensure(
        answered == placement::RANGES,
        "the resumed placement did not answer every position",
    )?;
    let status = fixture::status(run, &partial.root, &partial.dir)?;
    ensure(
        status == report,
        "offline code-layout status disagrees with the resumed reply",
    )?;
    Ok((report, answered, 1))
}
