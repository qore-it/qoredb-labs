//! One tampered extent file and one whole withheld group: the file is rewritten
//! whole, the group waits without credit, refuses every return and completes on
//! its own explicit return.
use super::tools;
use super::{
    Control, EMPTIED, Fixture, HELD, INTERVAL_MS, Phase, RANGES, Result, Run, answers, copy_dir,
    copy_run, ensure, invalid, layout::Placed, paused, tools::request,
};
use crate::check_store::extent::{Sheet, WIDTH};
use crate::check_store::scrub::Status;
use serde_json::json;
use std::path::Path;

pub(super) struct Recovered {
    pub repaired: Status,
    pub repaired_extent: u64,
    pub repaired_slot: u8,
    pub held: Status,
    pub emptied_group: u8,
    pub complete: Status,
    pub degraded_mask: u8,
    pub degraded_answers: u64,
    pub refusals: u64,
    pub malformed: u64,
}

fn repaired(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    placed: &Placed,
) -> Result<(Status, u64, u8)> {
    let sheet = Sheet::derive(&control.objects, WIDTH)?;
    let (slot, pieces, bytes) = sheet
        .first_file(0)
        .ok_or_else(|| invalid("the first extent holds no file"))?;
    ensure(
        pieces >= 2,
        "the damaged extent file carries no neighbouring piece",
    )?;
    let root = copy_run(run, &placed.root, "extent-repair-store")?;
    let dir = copy_dir(run, &placed.dir, "extent-repair")?;
    let inv = super::grouping::inspect(f, control, &sheet, &dir)?;
    let groups = crate::bench_server::frame_inventory::extents::groups(&inv)?;
    let name = &groups[0].name;
    let target = Path::new(&dir).join(format!("slot-{slot}")).join(name);
    let original = std::fs::read(
        Path::new(&placed.dir)
            .join(format!("slot-{slot}"))
            .join(name),
    )?;
    ensure(
        original.len() as u64 == bytes && std::fs::read(&target)? == original,
        "the copied extent file is not the control's bytes",
    )?;
    tools::corrupt(&target)?;
    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), Some(WIDTH as usize), Some(INTERVAL_MS), 1, 1),
        "extent-repair.log",
    )?;
    let mut peer = server.connect()?;
    let status = tools::settled(&mut peer, f.store, "the repaired extent file", |status| {
        status.passes >= 1
            && status.passes.checked_mul(RANGES) == Some(status.work.scanned_ranges)
            && status.work.members[slot].repaired >= 1
    })?;
    ensure(
        status.work.members[slot].damaged == 1 && status.work.members[slot].repaired == 1,
        "the sweep did not rewrite exactly one tampered piece as one file",
    )?;
    ensure(
        std::fs::read(&target)? == original,
        "the sweep restored different bytes than the control's",
    )?;
    server.finish(run)?;
    super::grouping::inspect(f, control, &sheet, &dir)?;
    Ok((status, 0, slot as u8))
}

/// One whole withheld group beside an emptied replacement group.
pub(super) fn exercise(
    run: &mut Run<'_>,
    f: &Fixture,
    control: &Control,
    placed: &Placed,
) -> Result<Recovered> {
    let (repaired_status, repaired_extent, repaired_slot) = repaired(run, f, control, placed)?;
    let root = copy_run(run, &placed.root, "extent-recovery-store")?;
    let dir = copy_dir(run, &placed.dir, "extent-recovery")?;
    let removed = tools::empty_group(&dir, EMPTIED)?;
    ensure(
        removed >= 4,
        "the emptied group held fewer files than the four groups it groups",
    )?;
    let hidden = tools::hide_group(run, &dir, HELD)?;
    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), Some(WIDTH as usize), Some(INTERVAL_MS), 1, 1),
        "extent-held.log",
    )?;
    let mut peer = server.connect()?;
    let held = tools::settled(&mut peer, f.store, "the waiting phase", |status| {
        status.phase == Phase::Waiting
    })?;
    ensure(
        held.waiting(HELD)
            && held.interval_ms == Some(INTERVAL_MS)
            && held.passes == 0
            && held.verified_through == 0
            && held.verified_ranges == 0
            && held.target_through == RANGES
            && held.through == RANGES
            && held.ranges == RANGES,
        "the automatic pass did not park waiting without credit",
    )?;
    ensure(
        tools::steady(&mut peer, f.store, &held)? == held,
        "a waiting grouped bind kept scrubbing",
    )?;
    let mask = tools::withheld_mask(HELD);
    tools::live(&mut peer, f.store, mask)?;
    let mut refusals = 0;
    for group in [u64::from(HELD), u64::from((HELD + 1) % 4)] {
        ensure(
            tools::refused(&mut peer, request(group))?,
            "a held or foreign group admitted a return",
        )?;
        refusals += 1;
    }
    let mut probe = server.connect()?;
    ensure(
        tools::refused(&mut probe, json!({"op": "code_scrub_return"}))?,
        "a malformed return was admitted",
    )?;
    refusals += 1;
    let malformed = 1;
    ensure(
        tools::status(&mut peer, f.store)? == held,
        "a refused return changed the held state or credited the prefix",
    )?;
    let degraded_answers = answers(&mut peer, f)?;
    tools::restore_group(&dir, &hidden)?;
    ensure(
        peer.code_scrub_return(HELD)?,
        "the restored group was not admitted",
    )?;
    let complete = tools::settled(&mut peer, f.store, "the completed return", |status| {
        status.phase == Phase::Complete
    })?;
    ensure(
        complete.complete(HELD)
            && complete.passes == 1
            && complete.verified_through == RANGES
            && complete.verified_ranges == RANGES
            && complete.through == RANGES
            && complete.same_work(&held),
        "the explicit return did not verify the held group exactly once",
    )?;
    ensure(
        tools::refused(&mut peer, request(u64::from(HELD)))?,
        "a completed bind admitted another return",
    )?;
    refusals += 1;
    tools::live(&mut peer, f.store, mask)?;
    let restored = tools::walk(&dir)?;
    super::grouping::inspect(f, control, &Sheet::derive(&control.objects, WIDTH)?, &dir)?;
    ensure(
        restored.files() == placed.layout.files && restored.total() == placed.layout.coded_bytes,
        "the returned directories are not the original grouped files",
    )?;
    server.finish(run)?;

    let server = tools::grouped(
        run,
        &root,
        f,
        &dir,
        tools::launch(&paused(), None, None, 1, 1),
        "extent-recovered.log",
    )?;
    let mut peer = server.connect()?;
    tools::live(&mut peer, f.store, u8::MAX)?;
    server.finish(run)?;
    Ok(Recovered {
        repaired: repaired_status,
        repaired_extent,
        repaired_slot,
        held,
        emptied_group: EMPTIED,
        complete,
        degraded_mask: mask,
        degraded_answers,
        refusals,
        malformed,
    })
}
