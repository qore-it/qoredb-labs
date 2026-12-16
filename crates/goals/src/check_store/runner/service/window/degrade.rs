//! Two coded groups unavailable: every point must still verify from the one
//! surviving assigned pair, with the durable mask layout unchanged.
use super::*;

pub(super) struct Degraded {
    pub reply: Window,
    pub donors: [u64; model::MEMBERS],
    pub available_mask: u8,
    pub answered: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    windowed: &routed::Placed,
) -> Result<Degraded> {
    let dir = copy_dir(run, &windowed.dir, "window-degraded")?;
    for group in [1u8, 3] {
        withhold_group(&dir, group)?;
    }
    let server = host(
        run,
        &windowed.root,
        f,
        &dir,
        &Launch::policy(paused()),
        "window-degraded.log",
    )?;
    ensure(
        server.ready().code_placement.as_deref() == Some(Mode::Window.label()),
        "a degraded binding did not inherit the stored window",
    )?;
    let mut peer = server.connect()?;
    let reply = tools::reply(&mut peer, f.store, RANGES)?;
    ensure(
        !reply.counted(),
        "a degraded bind did not reset the window counters",
    )?;
    let layout = tools::layout(&mut peer, f.store)?;
    ensure(
        layout == windowed.layout,
        "a lost coded group changed the durable mask layout",
    )?;
    let answered = answers(&mut peer, f)?;
    let live = crate::check_store::tier_code::Status::parse(peer.tier_code()?)?;
    let mut donors = layout.slot_bytes;
    for (slot, bytes) in donors.iter_mut().enumerate() {
        if slot / 2 % 2 == 1 {
            *bytes = 0;
        }
    }
    ensure(
        live.store_id == f.store
            && live.available_mask == 0x33
            && live.enabled
            && live.shard_reads == 2 * answered
            && live.verified_reads == answered
            && live.pair_checks == answered
            && live.pair_rejections == 0
            && live.invalid_lengths == 0
            && live.slot_read_bytes == donors,
        "degraded reads did not use exactly the surviving assigned pair",
    )?;
    server.finish(run)?;
    ensure(
        answered == RANGES,
        "a lost coded group did not answer every routed point",
    )?;
    Ok(Degraded {
        reply,
        donors,
        available_mask: live.available_mask,
        answered,
    })
}
