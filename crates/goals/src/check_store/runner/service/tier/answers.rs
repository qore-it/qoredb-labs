use super::super::{Host, Result, Run, ensure, history::Answers};
use super::{fixture::Fixture, status::Status};
use crate::bench_server::protocol::Tier;
use crate::check_store::tier as evidence;
use std::path::Path;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, resumed: &Status) -> Result<Answers> {
    let policy = Tier {
        interval_ms: evidence::PARKED_MS,
        paused: false,
    };
    let server = Host::tiered(
        run,
        &f.root,
        f.store,
        Path::new(&f.dir),
        &policy,
        "tier-answers.log",
    )?;
    let mut peer = server.connect()?;
    let status = Status::read(&mut peer)?;
    status.invariants(f.store, Some(policy))?;
    ensure(
        status.durable() == resumed.durable() && status.moves == 0 && !status.pending,
        "a fully routed copy moved again",
    )?;
    let answers = f.history.capture(&mut peer)?;
    f.history.replay(&mut peer)?;
    server.finish(run)?;
    let server = Host::plain(run, &f.base, f.store, "tier-base.log")?;
    let mut peer = server.connect()?;
    f.history.replay(&mut peer)?;
    answers.compare(&mut peer, evidence::RESUMED_HEAD)?;
    let single = Status::read(&mut peer)?;
    single.invariants(f.store, None)?;
    single.durable().local()?;
    ensure(
        single.sealed_through == evidence::SEALED && single.object_reads == 0,
        "the control changed its sealed prefix or used external objects",
    )?;
    server.finish(run)?;
    Ok(answers)
}
