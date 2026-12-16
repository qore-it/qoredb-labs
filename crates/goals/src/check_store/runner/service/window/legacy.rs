//! A legacy cycle binding on the same objects: thirteen fields, a 108-byte
//! marker and a window reply that counts nothing.
use super::*;

pub(super) struct Legacy {
    pub report: Reported,
    pub window: Window,
    pub answered: u64,
    pub statuses: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Legacy> {
    let root = f.copy(run, "window-legacy-store")?;
    let dir = slots(run, "window-legacy")?;
    let server = host(
        run,
        &root,
        f,
        &dir,
        &Launch::policy(policy()).with(Policy::Cycle.label()),
        "window-legacy.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Policy::Cycle.label()),
        "readiness did not echo the legacy cycle control",
    )?;
    let mut peer = server.connect()?;
    wait_routed(&mut peer, f.store, RANGES)?;
    let report = report(&mut peer, f.store)?;
    let window = tools::reply(&mut peer, f.store, RANGES)?;
    ensure(
        window.mode == Policy::Cycle.label()
            && window.limit == 0
            && !window.counted()
            && window.last_mask.0.is_none(),
        "a legacy cycle binding counted a window or claimed a mask",
    )?;
    ensure(
        report.enabled
            && report.durable
            && report.marker_bytes == placement::MARKER_BYTES
            && report.bucket_bytes != control.report.bucket_bytes,
        "the legacy cycle marker or bucket row changed",
    )?;
    let answered = answers(&mut peer, f)?;
    server.finish(run)?;
    ensure(
        report == placement::expected(Policy::Cycle, f.store, RANGES, &control.objects, true)?
            && answered == RANGES,
        "the legacy cycle control disagrees with its independent derivation",
    )?;
    let status = tools::offline_legacy(run, &root, &dir)?;
    ensure(
        status == report,
        "offline code-layout status disagrees with the legacy reply",
    )?;
    Ok(Legacy {
        report,
        window,
        answered,
        statuses: 1,
    })
}
