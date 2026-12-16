//! Reuse the actual v18 stores, routes and independent point oracle.
use super::super::packing::plan::expected;
pub(super) use super::super::packing::plan::{Fixture, policy, question};
use super::super::transport::ProofHost;
use super::super::{Host, Peer, Result, Run, ensure};
use crate::bench_server::protocol::Tier;
use crate::check_store::proofs::{HEAD, Reply, THROUGH};
use serde_json::Value;
use std::path::Path;

pub(super) fn zero(reply: &Reply) -> bool {
    reply.frame_reads == 0 && reply.frame_bytes == 0
}

pub(super) fn answer(peer: &mut Peer, f: &Fixture, at: u64) -> Result<Value> {
    let answer = peer.rpc(question(f, at))?;
    ensure(
        answer == expected(&f.view, at)?,
        "a shared proof lookup changed its answer",
    )?;
    Ok(answer)
}

pub(super) fn counters(peer: &mut Peer, f: &Fixture) -> Result<Reply> {
    let reply = Reply::parse(peer.tier_proofs()?)?;
    let reads = crate::check_store::tier_read::Status::parse(peer.tier_reads()?)?;
    ensure(
        reply.store_id == f.store
            && reply.head == HEAD
            && reply.through == THROUGH
            && reads.store_id == reply.store_id
            && reads.head == reply.head
            && reads.through == reply.through
            && reads.frame_reads == reply.frame_reads
            && reads.frame_bytes == reply.frame_bytes,
        "the proof and verified-frame counters disagree",
    )?;
    Ok(reply)
}

pub(super) fn bind<'a>(
    dir: &'a str,
    packing: Option<&'a str>,
    read: &'a str,
    shared: bool,
) -> ProofHost<'a> {
    ProofHost {
        seal: None,
        dir: Path::new(dir),
        policy: Tier {
            interval_ms: 25,
            paused: true,
        },
        read,
        packing,
        shared,
    }
}

pub(super) fn host(
    run: &Run<'_>,
    f: &Fixture,
    root: &str,
    binding: &ProofHost<'_>,
    log: &str,
) -> Result<Host> {
    let seal = binding.packing.map(|_| policy());
    Host::proofs(
        run,
        root,
        f.store,
        ProofHost {
            seal: seal.as_ref(),
            ..*binding
        },
        log,
    )
}
