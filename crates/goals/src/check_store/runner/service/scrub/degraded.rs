//! One whole missing group on a copy whose replacement group is empty: the
//! automatic pass checks the three available groups, writes the emptied one
//! and parks waiting without crediting the held prefix.
use super::{
    Control, EMPTIED, Fixture, HELD, Host, INTERVAL, Peer, Phase, RANGES, Result, Run, Status,
    copy_dir, copy_run, ensure, paused, tools,
};
use std::path::{Path, PathBuf};

pub(super) struct Held {
    pub server: Host,
    pub peer: Peer,
    pub root: String,
    pub dir: String,
    pub status: Status,
    pub hidden: Vec<PathBuf>,
    pub mask: u8,
    pub answers: u64,
    pub refusals: u64,
    pub malformed: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Held> {
    let root = copy_run(run, &control.root, "scrub-degraded-store")?;
    let dir = copy_dir(run, &control.dir, "scrub-degraded")?;
    let removed = tools::empty_group(&dir, EMPTIED)?;
    ensure(
        removed == RANGES,
        "the emptied group did not hold exactly one piece for every sealed range",
    )?;
    let hidden = tools::hide_group(run, &dir, HELD)?;
    let server = Host::scrubbed(
        run,
        &root,
        f.store,
        Path::new(&dir),
        &paused(),
        INTERVAL,
        "scrub-degraded.log",
    )?;
    ensure(
        server.ready().code_scrub_ms == Some(INTERVAL)
            && server.ready().tier_code == Some(true)
            && server.ready().tier.is_some_and(|tier| tier.paused),
        "a degraded scrub did not bind paused with its interval",
    )?;
    let mut peer = server.connect()?;
    let status = tools::settled(&mut peer, f.store, "the waiting phase", |status| {
        status.phase == Phase::Waiting
    })?;
    ensure(
        status.waiting(HELD)
            && status.minimum_interval()
            && status.passes == 0
            && status.verified_through == 0
            && status.verified_ranges == 0
            && status.target_through == RANGES
            && status.target_ranges == RANGES
            && status.through == RANGES
            && status.ranges == RANGES,
        "the automatic pass did not park waiting without credit",
    )?;
    let steady = tools::steady(&mut peer, f.store, &status)?;
    ensure(steady == status, "a waiting bind kept scrubbing")?;
    let mask = tools::withheld_mask(HELD);
    tools::live(&mut peer, f.store, Some(mask))?;
    Ok(Held {
        server,
        peer,
        root,
        dir,
        status,
        hidden,
        mask,
        answers: 0,
        refusals: 0,
        malformed: 0,
    })
}
