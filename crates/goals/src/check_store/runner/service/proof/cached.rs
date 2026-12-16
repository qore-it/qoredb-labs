//! Build an unindexed version of the planned range and exercise a real cache miss and hit.
use super::super::{Host, Result, Run, ensure, packing, transport::ProofHost};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{FRAME_PACKING_PLANNED, TIER_READ_AUTO, Tier};
use crate::check_store::{
    proofs::{HEAD, Mode, Reply},
    tier_cache, tier_read,
};
use std::path::Path;

pub(super) struct Cached {
    pub cold: Reply,
    pub warm: Reply,
    pub whole_bytes: u64,
    pub saved: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Cached> {
    let dir = Path::new(&run.session.work).join("shared-proof-auto");
    std::fs::create_dir(&dir)?;
    let root =
        super::super::super::support::path_string(&dir.with_file_name("shared-proof-catalog"))?;
    packing::copy_store(run, &f.modes, "shared-proof-seed", &root)?;
    let server = Host::proofs(
        run,
        &root,
        f.store,
        ProofHost {
            dir: &dir,
            seal: Some(&fixture::policy()),
            packing: Some(FRAME_PACKING_PLANNED),
            read: TIER_READ_AUTO,
            shared: true,
            policy: Tier {
                interval_ms: 1,
                paused: false,
            },
        },
        "proof-transient.log",
    )?;
    let mut peer = server.connect()?;
    for n in 4..=HEAD {
        f.append(&mut peer, n)?;
    }
    packing::plan::wait_sealed(&mut peer, f.store)?;
    packing::plan::wait_routed(&mut peer, f.store)?;
    let before = tier_read::Status::parse(peer.tier_reads()?)?;
    fixture::answer(&mut peer, f, 2)?;
    let cold = Reply::parse(peer.tier_proofs()?)?;
    let first = tier_read::Status::parse(peer.tier_reads()?)?;
    ensure(
        cold.mode == Mode::Auto
            && cold.shared
            && cold.through == 0
            && fixture::zero(&cold)
            && first.whole_reads.checked_sub(before.whole_reads) == Some(1)
            && first.frame_reads == 0,
        "a cache miss did not read one whole object",
    )?;
    fixture::answer(&mut peer, f, 2)?;
    let warm = Reply::parse(peer.tier_proofs()?)?;
    let last = tier_read::Status::parse(peer.tier_reads()?)?;
    let cache = tier_cache::Status::parse(peer.tier_cache()?)?;
    ensure(
        warm.cache_lookups == 1
            && warm.reuses == 1
            && warm.frame_reads == 2
            && warm.frame_bytes == last.frame_bytes
            && last.frame_reads == 2
            && last.whole_reads == first.whole_reads
            && last.whole_bytes == first.whole_bytes
            && last.through == 0
            && cache.store_id == f.store
            && cache.hits == 1
            && cache.misses == 1
            && cache.admissions == 1
            && cache.resident_bytes == warm.cache_bytes,
        "a shared cache hit did not verify both frames",
    )?;
    let whole_bytes = first
        .whole_bytes
        .checked_sub(before.whole_bytes)
        .ok_or_else(|| super::super::invalid("whole counter rewound"))?;
    server.finish(run)?;
    Ok(Cached {
        cold,
        warm,
        whole_bytes,
        saved: cache.saved_bytes,
    })
}
