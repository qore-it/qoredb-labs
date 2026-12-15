//! Three refused command lines and the echo of both the disabled and the
//! explicit policy.
use super::super::{Host, Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::FRAME_PACKING_OFF;
use crate::check_store::packing as evidence;
use std::path::Path;

pub(super) fn exercise(run: &mut Run<'_>) -> Result<Fixture> {
    let f = Fixture::create(run)?;

    let plain = Host::plain(run, &f.control, f.store, "packing-plain.log")?;
    ensure(
        plain.ready().frame_packing.as_deref() == Some(FRAME_PACKING_OFF)
            && plain.ready().compact_frames == Some(false),
        "a plain service did not echo the disabled packing policy",
    )?;
    let mut peer = plain.connect()?;
    let idle = fixture::status(&mut peer, f.store)?;
    idle.off()?;
    ensure(
        idle.head == evidence::HEAD && idle.through == 0,
        "the unsealed control already reported a sealed prefix",
    )?;
    plain.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("check")?;
    let serve = |extra: Vec<String>| {
        let mut args = vec![
            "serve".into(),
            f.local.clone(),
            "--socket".into(),
            socket.display().to_string(),
        ];
        args.extend(extra);
        args
    };
    run.refused_usage(
        serve(vec!["--frame-packing".into(), "independent".into()]),
        "--frame-packing requires --compact-frames",
    )?;
    ensure(
        !socket.exists(),
        "an invalid packing invocation published a socket",
    )?;
    run.refused_usage(
        serve(vec![
            "--compact-frames".into(),
            "--frame-packing".into(),
            "temporal".into(),
        ]),
        "--compact-frames requires an explicit --partition-rows",
    )?;
    run.refused_usage(
        serve(vec![
            "--compact-frames".into(),
            "--partition-rows".into(),
            evidence::ROWS.to_string(),
            "--frame-packing".into(),
            "wide".into(),
        ]),
        "--frame-packing must be independent or temporal, got \"wide\"",
    )?;
    ensure(!socket.exists(), "a refused packing binding left a socket")?;
    Ok(f)
}
