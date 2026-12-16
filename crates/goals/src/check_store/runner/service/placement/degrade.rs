//! Two groups unavailable. Check the actual donors as well as every point.
use super::modes::Placed;
use super::{Fixture, Result, Run, answers, ensure, fixture};
use crate::check_store::placement;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, cycle: &Placed) -> Result<(u64, u8)> {
    let dir = fixture::copy_dir(run, &cycle.dir, "placement-degraded")?;
    fixture::withhold_group(&dir, 1)?;
    fixture::withhold_group(&dir, 3)?;
    let server = fixture::host(
        run,
        &cycle.root,
        f,
        &dir,
        &fixture::Launch::policy(fixture::paused()),
        "placement-degraded.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some("cycle"),
        "a degraded binding did not inherit the stored cycle",
    )?;
    let mut peer = server.connect()?;
    let report = fixture::report(&mut peer, f.store)?;
    ensure(
        report == cycle.report,
        "a lost coded group changed the durable placement accounting",
    )?;
    let answered = answers(&mut peer, f)?;
    let live = crate::check_store::tier_code::Status::parse(peer.tier_code()?)?;
    let mut donors = report.slot_bytes;
    for (i, n) in donors.iter_mut().enumerate() {
        if i / 2 % 2 == 1 {
            *n = 0;
        }
    }
    ensure(
        live.store_id == f.store
            && live.available_mask == 0x33
            && live.enabled
            && live.shard_reads == 2 * answered
            && live.verified_reads == answered
            && live.pair_checks == answered
            && live.pair_rejections == 0
            && live.invalid_lengths == 0
            && live.slot_read_bytes == donors,
        "degraded reads did not use exactly the surviving assigned pair",
    )?;
    server.finish(run)?;
    ensure(
        answered == placement::RANGES,
        "a lost coded group did not answer every routed point",
    )?;
    Ok((answered, live.available_mask))
}
