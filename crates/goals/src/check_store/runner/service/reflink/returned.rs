use super::super::extent::{
    grouping::inspect,
    tools::{empty_group, hide_in, refused, restore_group},
};
use super::{
    Capability, Control, EMPTIED, Fixture, HELD, Phase, Result, Run, WIDTH, admission::Admission,
    answers, copy_dir, copy_run, ensure, paused, tools,
};
use crate::check_store::{
    extent::Sheet,
    reflink::{Reading, file, sweep},
};
use std::{fs, path::Path};

pub(super) struct Done {
    pub held: Reading,
    pub returned: Reading,
    pub answers: u64,
    pub malformed: u64,
}

pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    capability: Capability,
    source: &Admission,
) -> Result<Done> {
    let root = copy_run(run, &source.root, "reflink-return-store")?;
    let dir = copy_dir(run, &source.dir, "reflink-return")?;
    let sheet = Sheet::derive(&control.objects, WIDTH)?;
    let (extent, slot) = file(&sheet, Some(HELD))?;
    let path = tools::mapped(f, control, &sheet, &dir, extent, slot)?;
    let mut damaged = fs::read(&path)?;
    tools::corrupt(&mut damaged, control, &sheet, extent, slot, &[0])?;
    fs::write(&path, &damaged)?;
    let hidden = hide_in(
        &dir,
        HELD,
        &Path::new(&run.session.work).join("reflink-stash"),
    )?;
    let removed = empty_group(&dir, EMPTIED)?;
    let server = tools::start(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), None, true),
        "reflink-held.log",
    )?;
    ensure(
        server.ready().reflink_repair == Some(true),
        "missing degraded opt-in echo",
    )?;
    let mut peer = server.connect()?;
    let held = tools::settled(&mut peer, f.store, "a parked sweep", |s| s.waiting(HELD))?;
    sweep(
        f.store,
        &control.objects,
        &sheet,
        capability,
        &held,
        Phase::Waiting,
    )?;
    ensure(
        held.status
            .work
            .members
            .iter()
            .map(|m| m.created)
            .sum::<u64>()
            == removed,
        "not all files were created",
    )?;
    let mut probe = server.connect()?;
    ensure(
        refused(&mut probe, serde_json::json!({"op":"code_scrub_return"}))?,
        "malformed return was accepted",
    )?;
    restore_group(&dir, &hidden)?;
    ensure(
        tools::status(&mut peer, f.store)? == held && fs::read(&path)? == damaged,
        "repair started before explicit return",
    )?;
    ensure(peer.code_scrub_return(HELD)?, "return refused")?;
    let returned = tools::settled(&mut peer, f.store, "a verified return", |s| {
        s.complete(HELD)
    })?;
    sweep(
        f.store,
        &control.objects,
        &sheet,
        capability,
        &returned,
        Phase::Complete,
    )?;
    ensure(
        returned.status.work == held.status.work,
        "return rewrote held charges",
    )?;
    let answers = answers(&mut peer, f)?;
    server.finish(run)?;
    inspect(f, control, &sheet, &dir)?;
    Ok(Done {
        held,
        returned,
        answers,
        malformed: 1,
    })
}
