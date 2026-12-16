use super::super::extent::grouping::inspect;
use super::{
    Capability, Control, Fixture, Phase, RANGES, Result, Run, WIDTH, admission::Admission, answers,
    copy_dir, copy_run, ensure, paused, tools,
};
use crate::check_store::{
    extent::Sheet,
    reflink::{Reading, file, sweep},
};
use std::fs;

pub(super) struct Swept {
    pub live: Reading,
    pub answers: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    capability: Capability,
    source: &Admission,
) -> Result<Swept> {
    let sheet = Sheet::derive(&control.objects, WIDTH)?;
    let (extent, slot) = file(&sheet, None)?;
    let root = copy_run(run, &source.root, "reflink-live-store")?;
    let dir = copy_dir(run, &source.dir, "reflink-live")?;
    let path = tools::mapped(f, control, &sheet, &dir, extent, slot)?;
    let mut damaged = fs::read(&path)?;
    tools::corrupt(&mut damaged, control, &sheet, extent, slot, &[0])?;
    fs::write(&path, damaged)?;
    let server = tools::start(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), None, true),
        "reflink-live.log",
    )?;
    ensure(
        server.ready().reflink_repair == Some(true),
        "missing opt-in echo",
    )?;
    let mut peer = server.connect()?;
    let live = tools::settled(&mut peer, f.store, "a repaired sweep", |s| {
        s.passes >= 1
            && s.verified_through == RANGES
            && s.passes.checked_mul(RANGES) == Some(s.work.scanned_ranges)
    })?;
    sweep(
        f.store,
        &control.objects,
        &sheet,
        capability,
        &live,
        Phase::Scanning,
    )?;
    let answers = answers(&mut peer, f)?;
    server.finish(run)?;
    inspect(f, control, &sheet, &dir)?;
    Ok(Swept { live, answers })
}
