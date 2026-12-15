//! Explicit protection is independent of movement: a paused tier binding
//! still verifies and copies the already routed prefix and answers exactly.
use super::fixture::{self, REPEAT_MS, no_cap, paused};
use super::{Fixture, Host, MirrorBinding, Result, Run, ensure};
use crate::check_store::tier as evidence;
use crate::check_store::tier::Status as TierStatus;
use serde_json::json;
use std::path::Path;

pub(super) struct Paused {
    pub tier_through: u64,
    pub tier_moves: u64,
    pub mirror_created: u64,
    pub mirror_through: u64,
    pub answers: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Paused> {
    let mirror = fixture::directory(run, "mirror-paused")?;
    let policy = paused();
    let server = Host::mirrored(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        policy,
        MirrorBinding {
            dir: Path::new(&mirror),
            options: no_cap(REPEAT_MS),
        },
        "mirror-paused.log",
    )?;
    ensure(
        server.ready().tier == Some(policy),
        "readiness did not echo the paused tier binding",
    )?;
    let mut peer = server.connect()?;
    let status = fixture::wait_complete(&mut peer, f.store, evidence::SEALED)?;
    ensure(
        status.created == evidence::SEALED_RANGES
            && status.written_bytes == fixture::external_bytes(f)
            && status.through == evidence::SEALED
            && !status.pending,
        "a paused bind did not protect the routed prefix",
    )?;
    let tier = TierStatus::read(&mut peer)?;
    tier.invariants(f.store, Some(policy))?;
    ensure(
        tier.through == evidence::SEALED
            && tier.partitions == evidence::SEALED_RANGES
            && tier.sealed_partitions == evidence::SEALED_RANGES
            && tier.moves == 0
            && tier.object_reads == 0
            && !tier.pending,
        "a paused bind moved or re-read external ranges",
    )?;
    let cut = f.history.view.cut(3);
    let probe = json!({"op":"point","cut":cut,"entity":"/tierread/a","selector":"latest"});
    ensure(
        peer.rpc(probe.clone())? == f.history.expected(&probe)?,
        "a protected paused bind answered differently from replay",
    )?;
    server.finish(run)?;

    Ok(Paused {
        tier_through: tier.through,
        tier_moves: tier.moves,
        mirror_created: status.created,
        mirror_through: status.through,
        answers: 1,
    })
}
