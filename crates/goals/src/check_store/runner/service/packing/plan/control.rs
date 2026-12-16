//! The compact-only and independent three-frame controls over the same history.
use super::super::super::{Result, Run, ensure};
use super::answers::{self, Answers};
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{
    FRAME_PACKING_INDEPENDENT, FRAME_PACKING_OFF, TIER_READ_FRAME,
};
use crate::check_store::packing_plan::ROWS;

pub(super) struct Control {
    pub compact_stored: u64,
    pub compact_lengths: [u64; ROWS],
    pub dense_stored: u64,
    pub dense_lengths: [u64; ROWS],
    pub dense_digests: [[u8; 32]; ROWS],
    pub answers: Answers,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Control> {
    let server = fixture::host(
        run,
        &f.compact,
        f.store,
        Some(&f.dirs[0]),
        FRAME_PACKING_OFF,
        Some(TIER_READ_FRAME),
        "plan-compact.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_OFF)
            && server.ready().compact_frames == Some(true),
        "readiness did not echo the compact-only control",
    )?;
    let mut peer = server.connect()?;
    for n in 4..=fixture::HEAD {
        f.append(&mut peer, n)?;
    }
    fixture::wait_sealed(&mut peer, f.store)?;
    fixture::wait_routed(&mut peer, f.store)?;
    let plan = fixture::plan(&mut peer, f.store)?;
    ensure(
        plan.mode.label() == FRAME_PACKING_OFF
            && plan.through == fixture::THROUGH
            && plan.candidates == 0,
        "the compact-only control reported a plan",
    )?;
    let compact = answers::capture(f, &mut peer)?;
    server.finish(run)?;
    let compact_won = fixture::inspect(&f.dirs[0], f.store)?;
    ensure(
        compact_won
            .iter()
            .all(|frame| frame.codec <= 2 && frame.anchor.is_none()),
        "the compact-only control stored a packed body",
    )?;
    let compact_stored = fixture::total(&compact_won)?;
    let compact_lengths = fixture::lengths(&compact_won)?;
    ensure(compact_stored > 0, "the control stored no frame")?;

    let server = fixture::host(
        run,
        &f.control,
        f.store,
        Some(&f.dirs[1]),
        FRAME_PACKING_INDEPENDENT,
        Some(TIER_READ_FRAME),
        "plan-control.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_INDEPENDENT),
        "readiness did not echo the independent control",
    )?;
    let mut peer = server.connect()?;
    for n in 4..=fixture::HEAD {
        f.append(&mut peer, n)?;
    }
    fixture::wait_sealed(&mut peer, f.store)?;
    fixture::wait_routed(&mut peer, f.store)?;
    let status = fixture::status(&mut peer)?;
    ensure(
        status.mode == FRAME_PACKING_INDEPENDENT
            && status.packed_layout
            && status.through == fixture::THROUGH
            && status.batches == fixture::RANGES
            && status.transactions == fixture::THROUGH
            && status.independent == fixture::THROUGH
            && status.temporal == 0
            && status.unchanged == 0
            && status.anchor_bytes == 0
            && status.input_bytes == compact_stored,
        "the independent policy did not install one body per version",
    )?;
    let plan = fixture::plan(&mut peer, f.store)?;
    ensure(
        plan.mode.label() == FRAME_PACKING_INDEPENDENT
            && plan.candidates == 0
            && plan.selected == 0,
        "the independent control reported a plan",
    )?;
    let live = answers::capture(f, &mut peer)?;
    ensure(
        live.len() == compact.len(),
        "the control answer sets disagree",
    )?;
    live.compare(&mut peer, "the independent control")?;
    compact.compare(&mut peer, "the compact control")?;
    server.finish(run)?;

    let won = fixture::inspect(&f.dirs[1], f.store)?;
    ensure(
        won.iter()
            .all(|frame| frame.codec == 3 && frame.anchor.is_none()),
        "the independent copy did not store one codec-3 body per version",
    )?;
    let stored = fixture::total(&won)?;
    let dense_lengths = fixture::lengths(&won)?;
    let dense_digests = std::array::from_fn(|index| won[index].digest);
    ensure(
        stored == status.output_bytes
            && stored < compact_stored
            && status.saved_bytes == compact_stored - stored
            && dense_lengths.iter().all(|length| *length > 0),
        "the independent bytes disagree with their counters or the control",
    )?;
    Ok(Control {
        compact_stored,
        compact_lengths,
        dense_stored: stored,
        dense_lengths,
        dense_digests,
        answers: live,
    })
}
