//! Every grouped range answers its newest version unchanged.
use super::{Fixture, RANGES, Result, Run, answers, ensure, layout::Placed, paused, tools};

pub(super) struct Answered {
    pub answered: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, placed: &Placed) -> Result<Answered> {
    let server = tools::grouped(
        run,
        &placed.root,
        f,
        &placed.dir,
        tools::launch(&paused(), Some(super::WIDTH as usize), None, 1, 1),
        "extent-answers.log",
    )?;
    ensure(
        server.ready().code_extent_ranges == Some(super::WIDTH as usize),
        "the grouped bind inherited no width",
    )?;
    let mut peer = server.connect()?;
    let answered = answers(&mut peer, f)?;
    ensure(
        answered == RANGES,
        "the grouped bind did not answer every sealed range",
    )?;
    let layout = tools::layout(&mut peer, f.store)?;
    ensure(
        layout == placed.layout,
        "the answered bind reported another grouped layout",
    )?;
    server.finish(run)?;
    Ok(Answered { answered })
}
