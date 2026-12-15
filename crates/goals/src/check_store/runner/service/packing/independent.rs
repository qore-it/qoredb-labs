//! Independent packing: every sealed frame gets its own codec-3 body only when
//! that body is strictly smaller than the compact winner.
use super::super::{Result, Run, ensure};
use super::answers::{self, Answers};
use super::control::Control;
use super::fixture::{self, Fixture, Won};
use crate::bench_server::protocol::FRAME_PACKING_INDEPENDENT;
use crate::check_store::packing as evidence;

pub(super) struct Independent {
    pub status: evidence::Status,
    pub won: Vec<Won>,
    pub stored: u64,
    pub answers: Answers,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Independent> {
    let server = fixture::host(
        run,
        &f.independent,
        f.store,
        Some(&f.independent_dir),
        FRAME_PACKING_INDEPENDENT,
        None,
        "packing-independent.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_INDEPENDENT)
            && server.ready().compact_frames == Some(true),
        "readiness did not echo the independent policy",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_sealed(&mut peer, f.store)?;
    let status = fixture::status(&mut peer, f.store)?;
    status.active(FRAME_PACKING_INDEPENDENT)?;
    ensure(
        status.independent == evidence::INDEPENDENT_FRAMES
            && status.temporal == 0
            && status.unchanged == 0
            && status.anchor_bytes == 0,
        "the independent policy did not install exactly one body per frame",
    )?;
    let saved = status
        .input_bytes
        .checked_sub(status.output_bytes)
        .ok_or_else(|| super::super::invalid("the independent output exceeds its input"))?;
    ensure(
        status.input_bytes == control.stored
            && status.output_bytes < control.stored
            && status.saved_bytes == saved
            && saved > 0,
        "the independent counters do not account for the compact control",
    )?;
    let routed = fixture::wait_routed(&mut peer, f.store)?;
    let answers = answers::capture(&f.view, &mut peer)?;
    server.finish(run)?;
    let won = fixture::inspect(&f.independent_dir, f.store)?;
    ensure(
        won.iter()
            .all(|frame| frame.codec == 3 && frame.anchor.is_none()),
        "the independent copy did not store one codec-3 body per frame",
    )?;
    let stored = fixture::total(&won)?;
    ensure(
        stored == status.output_bytes && stored == routed.frame_bytes && stored < control.stored,
        "the independent stored bytes differ from their counters or the control",
    )?;
    Ok(Independent {
        status,
        won,
        stored,
        answers,
    })
}
