use super::super::{Host, Result, Run, history::Answers};
use super::{Fixture, Partition, Status};
use crate::check_store::partition::HEAD;

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, policy: &Partition) -> Result<Answers> {
    let server = Host::partitioned(run, &f.part, f.store, policy, "partition-answers.log")?;
    let mut peer = server.connect()?;
    let answers = f.history.capture(&mut peer)?;
    f.history.replay(&mut peer)?;
    server.finish(run)?;
    let server = Host::plain(run, &f.base, f.store, "partition-base.log")?;
    let mut peer = server.connect()?;
    f.history.replay(&mut peer)?;
    Status::read(&mut peer)?.disabled(f.store, HEAD)?;
    answers.compare(&mut peer, HEAD)?;
    server.finish(run)?;
    Ok(answers)
}
