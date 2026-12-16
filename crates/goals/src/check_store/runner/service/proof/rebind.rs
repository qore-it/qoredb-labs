//! A cold paused rebind on the same v18 fixture resets the counters and
//! repeats exactly the shared dependent lookup.
use super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::TIER_READ_FRAME;
use crate::check_store::proofs::{Mode, Reply};

pub(super) struct Rebound {
    pub first: Reply,
    pub fresh: Reply,
    pub rebound: Reply,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Rebound> {
    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_FRAME, true),
        "proof-rebind-first.log",
    )?;
    let mut peer = server.connect()?;
    fixture::answer(&mut peer, f, 2)?;
    let first = fixture::counters(&mut peer, f)?;
    server.finish(run)?;

    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_FRAME, true),
        "proof-rebind-second.log",
    )?;
    let mut peer = server.connect()?;
    let fresh = fixture::counters(&mut peer, f)?;
    ensure(
        fixture::zero(&fresh)
            && fresh.head == f.view.head()
            && fresh.shared
            && fresh.mode == Mode::Frame,
        "a cold rebind did not reset the counters",
    )?;
    fixture::answer(&mut peer, f, 2)?;
    let rebound = fixture::counters(&mut peer, f)?;
    ensure(
        rebound.catalog_lookups == first.catalog_lookups
            && rebound.frame_reads == first.frame_reads
            && rebound.anchor_bytes == first.anchor_bytes
            && rebound.reuses == first.reuses,
        "the repeated cold lookup disagreed with the first bind",
    )?;
    server.finish(run)?;
    Ok(Rebound {
        first,
        fresh,
        rebound,
    })
}
