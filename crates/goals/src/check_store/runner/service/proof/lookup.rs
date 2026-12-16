//! Middle and last dependent versions, one independent version, and the
//! current two-record control on the same planned history.
use super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::TIER_READ_FRAME;
use crate::check_store::proofs::Reply;

fn probe(
    run: &mut Run<'_>,
    f: &Fixture,
    root: &str,
    dir: &str,
    shared: bool,
    at: u64,
    log: &str,
) -> Result<Reply> {
    let server = fixture::host(
        run,
        f,
        root,
        &fixture::bind(dir, None, TIER_READ_FRAME, shared),
        log,
    )?;
    let mut peer = server.connect()?;
    ensure(
        server.ready().share_proofs == Some(shared),
        "readiness did not echo the requested sharing",
    )?;
    fixture::answer(&mut peer, f, at)?;
    let reply = fixture::counters(&mut peer, f)?;
    server.finish(run)?;
    Ok(reply)
}

pub(super) fn independent(run: &mut Run<'_>, f: &Fixture) -> Result<Reply> {
    let reply = probe(
        run,
        f,
        &f.planned,
        &f.dirs[3],
        true,
        1,
        "proof-independent.log",
    )?;
    ensure(
        reply.shared && reply.anchor_reads == 0 && reply.frame_reads == 1,
        "an independent version read an anchor or more than one frame",
    )?;
    Ok(reply)
}

pub(super) fn dependent(run: &mut Run<'_>, f: &Fixture) -> Result<Reply> {
    let reply = probe(
        run,
        f,
        &f.planned,
        &f.dirs[3],
        true,
        2,
        "proof-dependent.log",
    )?;
    ensure(
        reply.shared
            && reply.catalog_lookups == 1
            && reply.frame_reads == 2
            && reply.anchor_reads == 1
            && reply.reuses == 1,
        "a shared dependent lookup did not read one record for both frames",
    )?;
    Ok(reply)
}

pub(super) fn adaptive(run: &mut Run<'_>, f: &Fixture) -> Result<Reply> {
    let reply = probe(
        run,
        f,
        &f.adaptive,
        &f.dirs[4],
        true,
        3,
        "proof-adaptive.log",
    )?;
    ensure(
        reply.shared
            && reply.catalog_lookups == 1
            && reply.frame_reads == 2
            && reply.anchor_reads == 1
            && reply.reuses == 1,
        "the adaptive dependent lookup did not share one record",
    )?;
    Ok(reply)
}

pub(super) fn control(run: &mut Run<'_>, f: &Fixture) -> Result<Reply> {
    let dense = probe(
        run,
        f,
        &f.control,
        &f.dirs[1],
        false,
        2,
        "proof-control-dense.log",
    )?;
    ensure(
        dense.catalog_lookups == 1 && dense.frame_reads == 1 && dense.anchor_reads == 0,
        "the independent v18 control did not read one record and one frame",
    )?;
    let reply = probe(
        run,
        f,
        &f.planned,
        &f.dirs[3],
        false,
        2,
        "proof-control.log",
    )?;
    ensure(
        !reply.shared
            && reply.catalog_lookups == 2
            && reply.frame_reads == 2
            && reply.anchor_reads == 1
            && reply.reuses == 0
            && reply.reused_bytes == 0,
        "the current path did not read two proof records",
    )?;
    Ok(reply)
}
