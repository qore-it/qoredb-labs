//! A rebound window keeps the durable prefix, resets every counter and serves
//! the routed points again; a flagless rebind inherits the stored window.
use super::*;

pub(super) fn restart(run: &mut Run<'_>, f: &Fixture, windowed: &routed::Placed) -> Result<Window> {
    let server = host(
        run,
        &windowed.root,
        f,
        &windowed.dir,
        &Launch::policy(paused()).with(Mode::Window.label()),
        "window-restart.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Mode::Window.label()),
        "a repeated explicit window was not accepted",
    )?;
    let mut peer = server.connect()?;
    let restarted = tools::reply(&mut peer, f.store, RANGES)?;
    ensure(
        tools::layout(&mut peer, f.store)? == windowed.layout,
        "a repeated explicit window changed the stored mask layout",
    )?;
    ensure(
        restarted.limit == u64::from(Mode::Window.limit()) && !restarted.counted(),
        "a rebound window did not reset its counters",
    )?;
    let answered = answers(&mut peer, f)?;
    server.finish(run)?;
    ensure(
        answered == RANGES,
        "a rebound window did not answer every routed point",
    )?;
    let status = tools::offline(run, &windowed.root, &windowed.dir)?;
    ensure(
        status == windowed.layout,
        "offline code-layout status disagrees with the restarted reply",
    )?;

    let sockets = SocketDir::create(std::path::Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    run.refused(
        vec![
            "serve".into(),
            windowed.root.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-code".into(),
            windowed.dir.clone(),
            "--code-placement".into(),
            CODE_PLACEMENT_BALANCED.into(),
            "--tier-paused".into(),
        ],
        "code placement conflicts with the external prefix",
    )?;
    ensure(
        !socket.exists(),
        "a conflicting mask policy published a socket",
    )?;
    drop(sockets);
    Ok(restarted)
}

pub(super) fn continued(
    run: &mut Run<'_>,
    f: &Fixture,
    windowed: &routed::Placed,
) -> Result<Window> {
    let server = host(
        run,
        &windowed.root,
        f,
        &windowed.dir,
        &Launch::policy(paused()),
        "window-continue.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Mode::Window.label())
            && server.ready().tier_code == Some(true),
        "a rebind without a placement flag did not inherit the stored window",
    )?;
    let mut peer = server.connect()?;
    let continued = tools::reply(&mut peer, f.store, RANGES)?;
    ensure(
        !continued.counted() && tools::layout(&mut peer, f.store)? == windowed.layout,
        "the inherited window changed the layout or kept stale counters",
    )?;
    let answered = answers(&mut peer, f)?;
    server.finish(run)?;
    ensure(
        answered == RANGES,
        "the inherited window did not answer every routed point",
    )?;
    let status = tools::offline(run, &windowed.root, &windowed.dir)?;
    ensure(
        status == windowed.layout,
        "offline code-layout status disagrees with the inherited reply",
    )?;
    Ok(continued)
}
