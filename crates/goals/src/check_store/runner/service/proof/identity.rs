//! A ready bind starts at zero; whole and local reads never count proof work.
use super::super::{Result, Run, ensure};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{TIER_READ_FRAME, TIER_READ_WHOLE};
use crate::check_store::proofs::{HEAD, LOCAL_HEAD, Mode, Reply, THROUGH};

pub(super) struct Identity {
    pub fresh: Reply,
    pub whole: Reply,
    pub local: Reply,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Identity> {
    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_FRAME, true),
        "proof-identity.log",
    )?;
    let mut peer = server.connect()?;
    ensure(
        server.ready().share_proofs == Some(true),
        "readiness did not echo shared proofs",
    )?;
    let fresh = fixture::counters(&mut peer, f)?;
    ensure(
        fresh.mode == Mode::Frame
            && fresh.shared
            && fresh.head == HEAD
            && fresh.through == THROUGH
            && fixture::zero(&fresh),
        "a fresh shared bind did not start at zero on the durable prefix",
    )?;
    ensure(
        fixture::counters(&mut peer, f)? == fresh,
        "the counters drifted without a lookup",
    )?;
    server.finish(run)?;

    let server = fixture::host(
        run,
        f,
        &f.planned,
        &fixture::bind(&f.dirs[3], None, TIER_READ_WHOLE, false),
        "proof-whole.log",
    )?;
    let mut peer = server.connect()?;
    ensure(
        server.ready().share_proofs == Some(false),
        "an unshared binding reported shared proofs",
    )?;
    fixture::answer(&mut peer, f, 2)?;
    let whole = Reply::parse(peer.tier_proofs()?)?;
    ensure(
        whole.store_id == f.store
            && whole.mode == Mode::Whole
            && !whole.shared
            && whole.head == HEAD
            && whole.through == THROUGH
            && fixture::zero(&whole),
        "a whole-object read counted proof work",
    )?;
    server.finish(run)?;

    let server = super::super::Host::plain(run, &f.modes, f.store, "proof-local.log")?;
    let mut peer = server.connect()?;
    fixture::answer(&mut peer, f, 1)?;
    let local = Reply::parse(peer.tier_proofs()?)?;
    ensure(
        local.store_id == f.store
            && local.mode == Mode::Whole
            && !local.shared
            && local.head == LOCAL_HEAD
            && local.through == 0
            && fixture::zero(&local),
        "a local read reported a proof index or counted work",
    )?;
    server.finish(run)?;
    Ok(Identity {
        fresh,
        whole,
        local,
    })
}
