//! The grouped bind, its layout replies and one complete healthy sweep.
use super::tools;
use super::{
    Control, Fixture, INTERVAL_MS, Phase, RANGES, Result, Run, WIDTH, answers, copy_run, ensure,
    paused, policy, slots,
};
use crate::check_store::extent::Layout;
use crate::check_store::scrub::Status;
use crate::check_store::tier_code;

/// One complete grouped sweep and the layout it was read beside.
pub(super) struct Placed {
    pub root: String,
    pub dir: String,
    pub layout: Layout,
    pub workers: crate::check_store::extent::Workers,
    pub healthy: Status,
    pub names: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Placed> {
    let root = copy_run(run, &f.root, "extent-store")?;
    let dir = slots(run, "extent")?;
    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&policy(), Some(WIDTH as usize), None, 1, 1),
        "extent-layout.log",
    )?;
    ensure(
        server.ready().code_extent_ranges == Some(WIDTH as usize)
            && server.ready().code_scrub_ms.is_none()
            && server.ready().code_scrub_batch.is_none()
            && server.ready().code_scrub_lanes.is_none()
            && server.ready().tier_code == Some(true),
        "readiness did not echo the requested width and no unrequested scrub",
    )?;
    let mut peer = server.connect()?;
    tools::wait_routed(&mut peer, f.store, RANGES)?;
    let layout = tools::layout(&mut peer, f.store)?;
    ensure(
        layout.width == WIDTH
            && layout.durable
            && layout.marker_bytes == crate::check_store::extent::MARKER_BYTES
            && layout.reference_bytes == crate::check_store::extent::REFERENCE_BYTES * RANGES
            && layout.extents == 4
            && layout.external_bytes
                == control
                    .objects
                    .iter()
                    .map(|object| object.length)
                    .sum::<u64>(),
        "the grouped layout is not four durable extents of the sealed bytes",
    )?;
    let workers = tools::workers(&mut peer, f.store, RANGES)?;
    ensure(
        workers.transfers == layout.extents && workers.quiet(),
        "the grouped bind did not install one transfer per extent without a scrub",
    )?;
    let live = tier_code::Status::parse(peer.tier_code()?)?;
    ensure(
        live.enabled && live.shards == tier_code::ROLES && live.available_mask == u8::MAX,
        "the grouped bind does not expose the four intact coded groups",
    )?;
    server.finish(run)?;
    let offline = tools::offline(run, &root, &dir)?;
    ensure(
        offline == layout,
        "the offline extent layout disagrees with the service reply",
    )?;

    let walked = tools::walk(&dir)?;
    ensure(
        walked.files() == layout.files && walked.total() == layout.coded_bytes,
        "the durable files are not the reported extent census",
    )?;

    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), Some(WIDTH as usize), Some(INTERVAL_MS), 1, 1),
        "extent-healthy.log",
    )?;
    let mut peer = server.connect()?;
    let healthy = tools::settled(&mut peer, f.store, "a complete grouped sweep", |status| {
        status.passes >= 1
            && status.verified_through == RANGES
            && status.passes.checked_mul(RANGES) == Some(status.work.scanned_ranges)
    })?;
    ensure(
        healthy.phase == Phase::Scanning
            && healthy.held_group.is_none()
            && healthy.interval_ms == Some(INTERVAL_MS)
            && healthy.target_through == RANGES
            && healthy.target_ranges == RANGES
            && healthy.return_work.zero()
            && healthy.work.members.iter().all(|member| {
                member.missing == 0
                    && member.damaged == 0
                    && member.created == 0
                    && member.repaired == 0
                    && member.written_bytes == 0
            }),
        "a healthy grouped sweep found damage or rewrote a file",
    )?;
    answers(&mut peer, f)?;
    server.finish(run)?;
    Ok(Placed {
        root,
        dir,
        layout,
        workers,
        healthy,
        names: walked.files(),
    })
}
