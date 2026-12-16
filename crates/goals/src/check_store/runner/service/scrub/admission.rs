//! Scrub admission: the interval is echoed only when requested, a coded bind
//! without it reports a disabled scrub, and three malformed lines are refused.
use super::{
    Control, Fixture, Host, INTERVAL, Launch, Phase, RANGES, RESET_MS, Result, Run, Status,
    copy_dir, copy_run, ensure, host, paused, tools,
};
use std::path::Path;

pub(super) struct Admission {
    pub enabled: u64,
    pub disabled: u64,
    pub usage: u64,
    pub refusals: u64,
    pub status: Status,
}

fn serve(root: &str, socket: &Path, extra: Vec<String>) -> Vec<String> {
    let mut args = vec![
        "serve".into(),
        root.into(),
        "--socket".into(),
        socket.display().to_string(),
    ];
    args.extend(extra);
    args
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Admission> {
    let root = copy_run(run, &control.root, "scrub-admit-store")?;
    let dir = copy_dir(run, &control.dir, "scrub-admit")?;
    let server = Host::scrubbed(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &paused(),
        RESET_MS,
        "scrub-admit.log",
    )?;
    ensure(
        server.ready().code_scrub_ms == Some(RESET_MS) && server.ready().tier_code == Some(true),
        "readiness did not echo the requested scrub interval",
    )?;
    let mut peer = server.connect()?;
    let enabled = tools::status(&mut peer, f.store)?;
    ensure(
        enabled.enabled()
            && enabled.interval_ms == Some(RESET_MS)
            && enabled.held_group.is_none()
            && enabled.external_through == RANGES
            && enabled.external_ranges == RANGES
            && enabled.target_through == RANGES,
        "an explicitly scrubbed coded bind did not start on its routed prefix",
    )?;
    server.finish(run)?;

    let server = host(
        run,
        &root,
        f,
        &dir,
        &Launch::policy(paused()),
        "scrub-plain.log",
    )?;
    ensure(
        server.ready().code_scrub_ms.is_none(),
        "a coded bind without the flag echoed a scrub interval",
    )?;
    let mut peer = server.connect()?;
    let status = tools::status(&mut peer, f.store)?;
    ensure(
        status.phase == Phase::Disabled
            && status.interval_ms.is_none()
            && status.held_group.is_none()
            && status.work.zero()
            && status.return_work.zero()
            && status.passes == 0
            && status.external_through == RANGES,
        "an unrequested coded bind did not report a disabled scrub",
    )?;
    let refused = tools::refused(&mut peer, tools::request(0))?;
    ensure(refused, "a disabled scrub admitted a group return")?;
    server.finish(run)?;

    let sockets = crate::bench_server::process::SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    let mut usage = 0;
    for extra in [
        vec!["--code-scrub-ms".into(), INTERVAL.to_string()],
        vec![
            "--tier-dir".into(),
            dir.clone(),
            "--code-scrub-ms".into(),
            INTERVAL.to_string(),
            "--tier-paused".into(),
        ],
        vec![
            "--tier-code".into(),
            dir.clone(),
            "--code-scrub-ms".into(),
            (RESET_MS + 1).to_string(),
            "--tier-paused".into(),
        ],
    ] {
        run.refused_usage(serve(&root, &socket, extra), "--code-scrub-ms")?;
        usage += 1;
    }
    ensure(!socket.exists(), "a refused scrub interval left a socket")?;
    drop(sockets);
    Ok(Admission {
        enabled: 1,
        disabled: 1,
        usage,
        refusals: 1,
        status,
    })
}
