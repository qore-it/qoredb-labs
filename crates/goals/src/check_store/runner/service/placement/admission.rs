//! Coded placement admission: the policy is echoed on every coded binding,
//! the old lines still load, and three malformed lines are refused.
use super::{Fixture, Host, Result, Run, ensure, fixture};
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::{CODE_PLACEMENT_BALANCED, CODE_PLACEMENT_DIGEST};
use std::path::Path;

pub(super) struct Admission {
    pub enabled: u64,
    pub disabled: u64,
    pub refusals: u64,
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

pub(super) fn exercise(run: &mut Run<'_>) -> Result<(Fixture, Admission)> {
    let f = Fixture::create(run)?;
    let mut facts = Admission {
        enabled: 0,
        disabled: 0,
        refusals: 0,
    };
    let dir = fixture::slots(run, "placement-admit")?;
    let root = f.copy(run, "placement-admit-store")?;
    let server = fixture::host(
        run,
        &root,
        &f,
        &dir,
        &fixture::Launch::policy(fixture::paused()).with(CODE_PLACEMENT_DIGEST),
        "placement-admit.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(CODE_PLACEMENT_DIGEST)
            && server.ready().tier_code == Some(true),
        "readiness did not echo the explicit digest placement",
    )?;
    let mut peer = server.connect()?;
    let idle = fixture::report(&mut peer, f.store)?;
    ensure(
        idle.mode == crate::check_store::placement::Policy::Digest
            && idle.enabled
            && !idle.durable
            && idle.marker_bytes == 0
            && idle.external_through == 0
            && idle.external_ranges == 0
            && idle.bucket_bytes == [0; 8]
            && idle.slot_bytes == [0; 8]
            && idle.peak_link_bytes == 0,
        "an untouched digest binding reported placement work",
    )?;
    facts.enabled = 1;
    server.finish(run)?;

    let server = Host::plain(run, &root, f.store, "placement-control.log")?;
    ensure(
        server.ready().code_placement.is_none()
            && server.ready().tier_code.is_none_or(|code| !code),
        "a service without a coded binding echoed a placement policy",
    )?;
    facts.disabled = 1;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    run.refused_usage(
        serve(
            &root,
            &socket,
            vec![
                "--code-placement".into(),
                CODE_PLACEMENT_BALANCED.into(),
                "--tier-paused".into(),
            ],
        ),
        "--code-placement requires --tier-code",
    )?;
    facts.refusals += 1;
    run.refused_usage(
        serve(
            &root,
            &socket,
            vec![
                "--tier-code".into(),
                dir.clone(),
                "--code-placement".into(),
                "wide".into(),
                "--tier-paused".into(),
            ],
        ),
        "--code-placement must be digest, cycle or balanced, got \"wide\"",
    )?;
    facts.refusals += 1;
    run.refused_usage(
        serve(
            &root,
            &socket,
            vec![
                "--tier-dir".into(),
                dir.clone(),
                "--code-placement".into(),
                CODE_PLACEMENT_DIGEST.into(),
                "--tier-paused".into(),
            ],
        ),
        "--code-placement requires --tier-code",
    )?;
    facts.refusals += 1;
    ensure(!socket.exists(), "a refused placement left a socket")?;
    drop(sockets);
    Ok((f, facts))
}
