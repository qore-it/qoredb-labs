//! Sharing is accepted only with a frame or auto read mode, and every
//! ProofBinding route echoes its own readiness or is refused as usage.
use super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::{
    DEFAULT_TIER_CACHE_BYTES, FRAME_PACKING_OFF, FRAME_PACKING_PLANNED, TIER_READ_AUTO,
    TIER_READ_FRAME, TIER_READ_WHOLE,
};
use std::path::Path;

const USAGE_REASON: &str = "--share-proofs requires --tier-read frame or auto";

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<()> {
    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_FRAME, true),
        "proof-shared.log",
    )?;
    ensure(
        server.ready().share_proofs == Some(true)
            && server.ready().tier_read.as_deref() == Some(TIER_READ_FRAME)
            && server.ready().compact_frames != Some(true)
            && server
                .ready()
                .frame_packing
                .as_deref()
                .is_none_or(|mode| mode == FRAME_PACKING_OFF),
        "readiness did not echo the plain shared frame binding",
    )?;
    server.finish(run)?;

    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_AUTO, true),
        "proof-auto.log",
    )?;
    ensure(
        server.ready().share_proofs == Some(true)
            && server.ready().tier_read.as_deref() == Some(TIER_READ_AUTO)
            && server.ready().tier_cache_bytes == Some(DEFAULT_TIER_CACHE_BYTES),
        "readiness did not echo the shared auto binding",
    )?;
    server.finish(run)?;

    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], Some(FRAME_PACKING_OFF), TIER_READ_FRAME, true),
        "proof-compact.log",
    )?;
    ensure(
        server.ready().share_proofs == Some(true)
            && server.ready().compact_frames == Some(true)
            && server
                .ready()
                .frame_packing
                .as_deref()
                .is_none_or(|mode| mode == FRAME_PACKING_OFF)
            && server.ready().partition.as_ref() == Some(&fixture::policy()),
        "readiness did not echo the compact-only shared binding",
    )?;
    server.finish(run)?;

    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(
            &f.dirs[3],
            Some(FRAME_PACKING_PLANNED),
            TIER_READ_FRAME,
            true,
        ),
        "proof-planned.log",
    )?;
    ensure(
        server.ready().share_proofs == Some(true)
            && server.ready().compact_frames == Some(true)
            && server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_PLANNED),
        "readiness did not echo the planned shared binding",
    )?;
    server.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("proof")?;
    let serve = |extra: Vec<String>| {
        let mut args = vec![
            "serve".into(),
            f.planned.clone(),
            "--socket".into(),
            socket.display().to_string(),
            "--tier-dir".into(),
            f.dirs[3].clone(),
        ];
        args.extend(extra);
        args
    };
    run.refused_usage(serve(vec!["--share-proofs".into()]), USAGE_REASON)?;
    run.refused_usage(
        serve(vec![
            "--tier-read".into(),
            TIER_READ_WHOLE.into(),
            "--share-proofs".into(),
        ]),
        USAGE_REASON,
    )?;
    ensure(!socket.exists(), "a refused shared binding left a socket")?;
    Ok(())
}
