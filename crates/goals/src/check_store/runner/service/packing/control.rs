//! The compact-only control: the same sealed history with no packing policy, so
//! every frame keeps the compact or original representation.
use super::super::{Result, Run, ensure};
use super::answers::{self, Answers};
use super::fixture::{self, Fixture, Won};
use crate::bench_server::placement::Status as Sealed;
use crate::bench_server::protocol::FRAME_PACKING_OFF;
use crate::check_store::packing as evidence;

pub(super) struct Control {
    pub sealed: Sealed,
    pub status: evidence::Status,
    pub won: Vec<Won>,
    pub stored: u64,
    pub answers: Answers,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Control> {
    let server = fixture::host(
        run,
        &f.control,
        f.store,
        Some(&f.control_dir),
        FRAME_PACKING_OFF,
        None,
        "packing-control.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_OFF)
            && server.ready().compact_frames == Some(true)
            && server.ready().partition.as_ref() == Some(&fixture::seal()),
        "readiness did not echo the compact control",
    )?;
    let mut peer = server.connect()?;
    let sealed = fixture::wait_sealed(&mut peer, f.store)?;
    ensure(
        sealed.partitions == evidence::RANGES
            && sealed.hot_rows == 0
            && sealed.packed_frame_bytes == sealed.stored_frame_bytes,
        "the control did not seal both ranges into one representation",
    )?;
    let status = fixture::status(&mut peer, f.store)?;
    status.off()?;
    ensure(
        status.through == evidence::HEAD,
        "the sealed control reported another prefix",
    )?;
    let routed = fixture::wait_routed(&mut peer, f.store)?;
    let answers = answers::capture(&f.view, &mut peer)?;
    ensure(
        answers.len() as u64 == evidence::ANSWERS,
        "the control did not serve the matched answer set",
    )?;
    server.finish(run)?;

    let won = fixture::inspect(&f.control_dir, f.store)?;
    ensure(
        won.iter()
            .all(|frame| frame.codec <= 2 && frame.anchor.is_none()),
        "the strict control stored a packed frame",
    )?;
    let stored = fixture::total(&won)?;
    ensure(
        stored == sealed.stored_frame_bytes
            && stored == routed.frame_bytes
            && routed.file_bytes == routed.frame_bytes + routed.directory_bytes,
        "the control bytes differ from its sealed and routed totals",
    )?;
    ensure(stored > 0, "the control stored no frame")?;
    Ok(Control {
        sealed,
        status,
        won,
        stored,
        answers,
    })
}
