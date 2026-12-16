//! Per-bind reset: an empty routed prefix binds idle and charges nothing, and
//! a rebind starts from zero, without a held group or inherited coverage.
use super::{
    Fixture, Host, Phase, RANGES, RESET_MS, Result, Run, Status, copy_run, ensure, paused,
    scrub_interval, slots, tools,
};
use std::path::Path;

pub(super) struct Reset {
    pub idle: Status,
    pub rebound: Status,
    pub refusals: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    complete: &super::returned::Returned,
) -> Result<Reset> {
    let root = copy_run(run, &f.root, "scrub-idle-store")?;
    let dir = slots(run, "scrub-idle")?;
    let server = Host::scrubbed(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &paused(),
        RESET_MS,
        "scrub-idle.log",
    )?;
    ensure(
        server.ready().code_scrub_ms == Some(RESET_MS) && server.ready().tier_code == Some(true),
        "readiness did not echo the largest scrub interval",
    )?;
    let mut peer = server.connect()?;
    let idle = tools::status(&mut peer, f.store)?;
    ensure(
        idle.phase == Phase::Idle
            && idle.interval_ms == Some(RESET_MS)
            && idle.held_group.is_none()
            && idle.target_through == 0
            && idle.target_ranges == 0
            && idle.through == 0
            && idle.ranges == 0
            && idle.passes == 0
            && idle.verified_through == 0
            && idle.verified_ranges == 0
            && idle.work.zero()
            && idle.return_work.zero(),
        "an empty routed prefix did not bind idle and uncharged",
    )?;
    let steady = tools::steady(&mut peer, f.store, &idle)?;
    ensure(steady == idle, "an idle scrub moved on its own")?;
    ensure(
        tools::refused(&mut peer, tools::request(0))?,
        "an idle scrub admitted a group return",
    )?;
    let refusals = 1;
    server.finish(run)?;

    ensure(
        scrub_interval(RESET_MS),
        "the reset interval is outside the documented range",
    )?;
    let server = Host::scrubbed(
        run,
        &complete.root,
        f.store,
        Path::new(&complete.dir),
        &paused(),
        RESET_MS,
        "scrub-rebound.log",
    )?;
    let mut peer = server.connect()?;
    let rebound = tools::status(&mut peer, f.store)?;
    ensure(
        rebound.phase == Phase::Scanning
            && rebound.interval_ms == Some(RESET_MS)
            && rebound.held_group.is_none()
            && rebound.passes == 0
            && rebound.verified_through == 0
            && rebound.verified_ranges == 0
            && rebound.return_work.zero()
            && rebound.target_through == RANGES
            && rebound.work.scanned_ranges <= 1,
        "a rebind inherited coverage, a held group or a return pass",
    )?;
    server.finish(run)?;
    Ok(Reset {
        idle,
        rebound,
        refusals,
    })
}
