//! Code-window admission: both masked policies need the coded route, readiness
//! echoes the requested one, and an unknown spelling keeps its legacy refusal.
use super::*;

pub(super) struct Admission {
    pub enabled: u64,
    pub disabled: u64,
    pub refusals: u64,
}

fn serve(root: &str, socket: &std::path::Path, extra: Vec<String>) -> Vec<String> {
    let mut args = vec![
        "serve".into(),
        root.into(),
        "--socket".into(),
        socket.display().to_string(),
    ];
    args.extend(extra);
    args
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Admission> {
    let mut facts = Admission {
        enabled: 0,
        disabled: 0,
        refusals: 0,
    };
    let dir = slots(run, "window-admit")?;
    let root = f.copy(run, "window-admit-store")?;
    for mode in [Mode::Online, Mode::Window] {
        let server = host(
            run,
            &root,
            f,
            &dir,
            &Launch::policy(paused()).with(mode.label()),
            "window-admit.log",
        )?;
        ensure(
            server.ready().code_placement.as_deref() == Some(mode.label())
                && server.ready().tier_code == Some(true),
            "readiness did not echo the requested mask policy",
        )?;
        let mut peer = server.connect()?;
        let idle = tools::reply(&mut peer, f.store, RANGES)?;
        let layout = tools::layout(&mut peer, f.store)?;
        ensure(
            !idle.counted()
                && idle.limit == u64::from(mode.limit())
                && layout.external_through == 0
                && layout.mask_bytes == [0; crate::check_store::window::MASK_ROWS]
                && !layout.durable
                && layout.marker_bytes == 0,
            "an untouched masked binding reported placement work",
        )?;
        facts.enabled += 1;
        server.finish(run)?;
    }

    let server = Host::plain(run, &root, f.store, "window-plain.log")?;
    ensure(
        server.ready().code_placement.is_none()
            && server.ready().tier_code.is_none_or(|code| !code),
        "a service without a coded binding echoed a mask policy",
    )?;
    facts.disabled += 1;
    server.finish(run)?;

    let sockets = SocketDir::create(std::path::Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    for (extra, needle) in [
        (
            vec!["--code-placement".to_owned(), Mode::Window.label().into()],
            "--code-placement requires --tier-code",
        ),
        (
            vec![
                "--tier-dir".to_owned(),
                dir.clone(),
                "--code-placement".into(),
                Mode::Online.label().into(),
            ],
            "--code-placement requires --tier-code",
        ),
        (
            vec![
                "--tier-code".to_owned(),
                dir.clone(),
                "--code-placement".into(),
                "wide".into(),
            ],
            "--code-placement must be digest, cycle or balanced, got \"wide\"",
        ),
    ] {
        let mut args = extra;
        args.push("--tier-paused".into());
        run.refused_usage(serve(&root, &socket, args), needle)?;
        facts.refusals += 1;
    }
    ensure(!socket.exists(), "a refused mask policy left a socket")?;
    drop(sockets);
    Ok(facts)
}
