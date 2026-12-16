//! The explicit return: restoring the original directories and admitting the
//! return verifies the held group with one helper, completes the bind and
//! leaves the foreground attachment degraded until a normal rebind.

use super::{
    Control, Fixture, HELD, Launch, Phase, RANGES, Result, Run, Status, answers, degraded::Held,
    ensure, host, paused, tools,
};

pub(super) struct Returned {
    /// The waiting state the return started from.
    pub held: Status,
    pub status: Status,
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
    pub mask: u8,
    pub answers: u64,
    pub refusals: u64,
    pub malformed: u64,
    pub root: String,
    pub dir: String,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    mut held: Held,
) -> Result<Returned> {
    tools::restore_group(&held.dir, &held.hidden)?;
    ensure(
        held.peer.code_scrub_return(HELD)?,
        "the restored group was not admitted",
    )?;
    let status = tools::settled(&mut held.peer, f.store, "the completed return", |status| {
        status.phase == Phase::Complete
    })?;
    ensure(
        status.complete(HELD)
            && status.passes == 1
            && status.verified_through == RANGES
            && status.verified_ranges == RANGES
            && status.through == RANGES
            && status.ranges == RANGES,
        "the explicit return did not verify the held group exactly once",
    )?;
    let verified = tools::inventory(control, &held.dir)?;
    tools::live(&mut held.peer, f.store, Some(held.mask))?;
    let answered = answers(&mut held.peer, f)?;
    ensure(
        tools::refused(&mut held.peer, tools::request(u64::from(HELD)))?,
        "a completed bind admitted another return",
    )?;
    let held_status = held.status.clone();
    let refusals = held.refusals + 1;
    let malformed = held.malformed;
    let (root, dir, mask) = (held.root.clone(), held.dir.clone(), held.mask);
    let answered = held.answers + answered;
    held.server.finish(run)?;

    let server = host(
        run,
        &root,
        f,
        &dir,
        &Launch::policy(paused()),
        "scrub-rebound-plain.log",
    )?;
    let mut peer = server.connect()?;
    tools::live(&mut peer, f.store, Some(u8::MAX))?;
    let rebound = answers(&mut peer, f)?;
    server.finish(run)?;
    Ok(Returned {
        held: held_status,
        status,
        names: verified.names,
        files: verified.files,
        bytes: verified.bytes,
        mask,
        answers: answered + rebound,
        refusals,
        malformed,
        root,
        dir,
    })
}
