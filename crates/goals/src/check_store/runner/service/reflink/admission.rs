//! Only the layout is inherited, not the repair policy.
use super::tools;
use super::{
    Control, Fixture, INTERVAL_MS, LAUNCH_REFUSALS, PAGE_REFUSALS, Phase, RANGES, Result, Run,
    WIDTH, ensure, paused, policy, slots,
};
use crate::bench_server::process::SocketDir;
use crate::check_store::scrub::Status;
use std::path::Path;

pub(super) struct Admission {
    pub root: String,
    pub dir: String,
    pub files: u64,
    pub coded_bytes: u64,
    pub refusals: u64,
}

/// One grouped bind that must complete a sweep with the opt-in flag. A bind
/// that routes and scrubs together may already have moved its target, so the
/// first sweep need not be a whole multiple of the final prefix.
fn swept(status: &Status) -> bool {
    status.phase == Phase::Scanning
        && status.passes >= 1
        && status.verified_through == RANGES
        && status.work.scanned_ranges >= RANGES
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Admission> {
    let root = super::copy_run(run, &f.root, "reflink-admission-store")?;
    let dir = slots(run, "reflink-admission")?;
    let server = tools::start(
        run,
        &root,
        f,
        &dir,
        tools::launch(&policy(), Some(WIDTH as usize), true),
        "reflink-admission.log",
    )?;
    ensure(
        server.ready().reflink_repair == Some(true)
            && server.ready().code_scrub_ms == Some(INTERVAL_MS)
            && server.ready().code_extent_ranges == Some(WIDTH as usize),
        "readiness did not echo the requested copy-on-write repair",
    )?;
    let mut peer = server.connect()?;
    super::super::placement::wait_routed(&mut peer, f.store, RANGES)?;
    let status = tools::settled(&mut peer, f.store, "a complete opt-in sweep", swept)?;
    ensure(
        status.work.zero() && status.return_work.zero(),
        "a healthy opt-in sweep charged a replacement",
    )?;
    let layout = tools::layout(&mut peer, f.store)?;
    let workers = tools::workers(&mut peer, f.store, RANGES)?;
    ensure(
        layout.width == WIDTH
            && layout.durable
            && workers.transfers == layout.extents
            && workers.scrub_batch == 1
            && workers.scrub_lanes == 1,
        "the opt-in bind did not install the grouped layout",
    )?;
    server.finish(run)?;

    let server = tools::start(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), None, true),
        "reflink-inherited.log",
    )?;
    ensure(
        server.ready().reflink_repair == Some(true)
            && server.ready().code_extent_ranges == Some(WIDTH as usize),
        "the rebind lost the inherited layout or requested repair policy",
    )?;
    let mut peer = server.connect()?;
    let again = tools::settled(&mut peer, f.store, "an inherited opt-in sweep", swept)?;
    ensure(
        again.work.zero() && again.return_work.zero(),
        "healthy rebind charged a clone",
    )?;
    server.finish(run)?;

    let server = tools::start(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), None, false),
        "reflink-plain.log",
    )?;
    ensure(
        server.ready().reflink_repair.is_none(),
        "an unrequested bind reported the opt-in repair",
    )?;
    let mut peer = server.connect()?;
    tools::plain(&mut peer, f.store, "a plain grouped sweep", swept)?;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    run.refused_usage(
        vec![
            "serve".into(),
            root.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-code".into(),
            dir.clone(),
            "--code-extent-ranges".into(),
            WIDTH.to_string(),
            "--tier-paused".into(),
            "--reflink-repair".into(),
        ],
        "--reflink-repair requires an explicit --code-scrub-ms",
    )?;
    ensure(
        !socket.exists(),
        "an opt-in repair without a scrub interval published a socket",
    )?;
    run.refused(
        vec![
            "serve".into(),
            control.root.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-code".into(),
            control.dir.clone(),
            "--code-scrub-ms".into(),
            INTERVAL_MS.to_string(),
            "--tier-paused".into(),
            "--reflink-repair".into(),
        ],
        "reflink repair requires grouped coded extents",
    )?;
    ensure(
        !socket.exists(),
        "an opt-in repair on an ungrouped layout published a socket",
    )?;
    drop(sockets);

    run.refused(
        vec![
            "repair-code".into(),
            control.root.clone(),
            "--tier-code".into(),
            control.dir.clone(),
            "--ranges".into(),
            "4".into(),
            "--reflink-repair".into(),
        ],
        "reflink repair requires grouped coded extents",
    )?;
    run.refused_usage(
        vec![
            "repair-code".into(),
            root.clone(),
            "--tier-code".into(),
            dir.clone(),
            "--source-dir".into(),
            control.dir.clone(),
            "--reflink-repair".into(),
        ],
        "--reflink-repair cannot be combined with --source-dir",
    )?;
    Ok(Admission {
        root,
        dir,
        files: layout.files,
        coded_bytes: layout.coded_bytes,
        refusals: LAUNCH_REFUSALS + PAGE_REFUSALS,
    })
}
