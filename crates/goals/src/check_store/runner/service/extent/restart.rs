//! The durable width: a rebind without the flag inherits it, and two
//! conflicting widths are refused before a socket is published.
use super::{Fixture, RANGES, Result, Run, WIDTH, answers, ensure, layout::Placed, paused, tools};
use crate::bench_server::process::SocketDir;
use crate::check_store::extent::{CONFLICTS, Workers};
use crate::check_store::scrub::Status;
use std::path::Path;

pub(super) struct Restarted {
    pub layout: crate::check_store::extent::Layout,
    pub workers: Workers,
    pub answered: u64,
    pub conflicts: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, placed: &Placed) -> Result<Restarted> {
    let server = tools::grouped(
        run,
        &placed.root,
        f,
        &placed.dir,
        tools::launch(&paused(), None, None, 1, 1),
        "extent-inherit.log",
    )?;
    ensure(
        server.ready().code_extent_ranges == Some(WIDTH as usize),
        "a rebind without the flag did not inherit the durable width",
    )?;
    let mut peer = server.connect()?;
    let layout = tools::layout(&mut peer, f.store)?;
    ensure(
        layout == placed.layout && layout.durable && layout.width == WIDTH,
        "the inherited bind reported another grouped layout",
    )?;
    let workers = tools::workers(&mut peer, f.store, RANGES)?;
    ensure(
        workers.idle(),
        "a rebind of the completed grouped prefix installed or scrubbed work",
    )?;
    let answered = answers(&mut peer, f)?;
    let status = Status::shape(peer.code_scrub()?)?;
    status.bound(f.store)?;
    status.check_cursors()?;
    status.check_phase()?;
    ensure(
        status.phase == super::Phase::Disabled && status.work.zero(),
        "a rebind without a scrub reported scrub work",
    )?;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    for width in [WIDTH + 1, WIDTH - 1] {
        run.refused(
            vec![
                "serve".into(),
                placed.root.clone(),
                "--socket".into(),
                socket.display().to_string(),
                "--tier-code".into(),
                placed.dir.clone(),
                "--code-extent-ranges".into(),
                width.to_string(),
                "--tier-paused".into(),
            ],
            "code extent width conflicts with the external prefix",
        )?;
        ensure(
            !socket.exists(),
            "a conflicting extent width published a socket",
        )?;
    }
    drop(sockets);
    Ok(Restarted {
        layout,
        workers,
        answered,
        conflicts: CONFLICTS,
    })
}
