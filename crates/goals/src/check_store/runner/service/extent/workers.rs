//! One conventional transfer per range and the bounded batched parallel scrub.
use super::{Control, Fixture, INTERVAL_MS, RANGES, Result, Run, copy_run, ensure, slots, tools};
use crate::check_store::extent::{BATCH, LANES, Workers};
use crate::check_store::extent::{Sheet, WIDTH};
use crate::check_store::scrub::Status;

pub(super) struct Parallel {
    pub status: Status,
    pub workers: Workers,
    pub legacy: Workers,
    pub legacy_layout: crate::check_store::extent::Layout,
}

/// The legacy coded bind: one transfer per range and no scrub at all.
pub(super) fn legacy(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
) -> Result<(Workers, crate::check_store::extent::Layout)> {
    let root = copy_run(run, &f.root, "extent-legacy-store")?;
    let dir = slots(run, "extent-legacy")?;
    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&super::policy(), None, None, 1, 1),
        "extent-legacy.log",
    )?;
    let mut peer = server.connect()?;
    tools::wait_routed(&mut peer, f.store, RANGES)?;
    let workers = tools::workers(&mut peer, f.store, RANGES)?;
    let longest = control
        .objects
        .iter()
        .map(|object| object.length)
        .max()
        .unwrap_or(0);
    ensure(
        workers.transfers == RANGES
            && workers.max_transfer_ranges == 1
            && workers.max_transfer_bytes == longest
            && workers.quiet(),
        "a conventional coded bind did not install one transfer per range",
    )?;
    let layout = tools::layout(&mut peer, f.store)?;
    ensure(
        layout.width == 0 && !layout.durable && layout.extents == 0 && layout.files == 0,
        "a conventional coded bind reported a grouped layout",
    )?;
    server.finish(run)?;
    Ok((workers, layout))
}

/// The batched parallel scrub over the already grouped prefix.
pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    placed: &super::layout::Placed,
) -> Result<Parallel> {
    let (legacy, legacy_layout) = legacy(run, f, control)?;
    ensure(
        legacy.transfers == RANGES,
        "the legacy control did not transfer every range",
    )?;
    let root = copy_run(run, &placed.root, "extent-parallel-store")?;
    let dir = super::copy_dir(run, &placed.dir, "extent-parallel")?;
    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(
            &super::paused(),
            Some(WIDTH as usize),
            Some(INTERVAL_MS),
            BATCH as usize,
            LANES as usize,
        ),
        "extent-parallel.log",
    )?;
    ensure(
        server.ready().code_scrub_batch == Some(BATCH as usize)
            && server.ready().code_scrub_lanes == Some(LANES as usize)
            && server.ready().code_extent_ranges == Some(WIDTH as usize),
        "readiness did not echo the batched lanes beside the width",
    )?;
    let mut peer = server.connect()?;
    tools::wait_routed(&mut peer, f.store, RANGES)?;
    let (status, workers) = tools::complete_turn(&mut peer, f.store)?;
    ensure(
        status.phase == super::Phase::Scanning
            && status.interval_ms == Some(INTERVAL_MS)
            && status.held_group.is_none()
            && status.return_work.zero(),
        "the batched bind did not settle after a complete sweep",
    )?;
    let extents = Sheet::derive(&control.objects, WIDTH)?.counts.len() as u64;
    ensure(
        workers.scrub_batch == BATCH
            && workers.scrub_lanes == LANES
            && workers.transfers == 0
            && workers.units >= extents
            && workers.turns >= workers.units.div_ceil(BATCH)
            && workers.max_batch_bytes > 0
            && workers.max_live_lanes == workers.max_batch_units.min(LANES),
        "the batched bind did not bill bounded turns, units and lanes",
    )?;
    server.finish(run)?;
    Ok(Parallel {
        status,
        workers,
        legacy,
        legacy_layout,
    })
}
