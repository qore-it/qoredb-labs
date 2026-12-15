//! An unclean kill, a recovery, a disabled rebind and a portable restore of the
//! single-file anchored copy. The durable layout must survive all four.
use super::super::{Result, Run, ensure};
use super::answers::Answers;
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{FRAME_PACKING_OFF, FRAME_PACKING_TEMPORAL};
use crate::check_store::packing as evidence;
use crate::check_store::runner::support::path_string;
use serde_json::json;
use std::path::Path;

pub(super) struct Recovery {
    pub reopened_batches: u64,
    pub reopened_records: u64,
    pub reopened_stored: u64,
    pub disabled_stored: u64,
    pub disabled_layout: bool,
    pub restored_stored: u64,
    pub restored_layout: bool,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, answers: &Answers) -> Result<Recovery> {
    let server = fixture::host(
        run,
        &f.local,
        f.store,
        None,
        FRAME_PACKING_TEMPORAL,
        None,
        "packing-local.log",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_sealed(&mut peer, f.store)?;
    let live = fixture::status(&mut peer, f.store)?;
    live.active(FRAME_PACKING_TEMPORAL)?;
    ensure(
        live.independent == evidence::TEMPORAL_FRAMES
            && live.temporal == evidence::TEMPORAL_RECORDS
            && live.anchor_bytes > 0,
        "the single-file anchored copy did not install six independent and six records",
    )?;
    answers.compare(&mut peer, "the single-file anchored copy")?;
    let (head, stored) = fixture::frames(&mut peer)?;
    ensure(
        head == evidence::HEAD && stored == live.output_bytes,
        "the single-file copy stored other bytes than its counters",
    )?;
    server.kill_counted(run)?;

    let recovered = run.cmd(vec!["recover".into(), f.local.clone()])?.0;
    ensure(
        recovered["info"]["head"] == json!(evidence::HEAD)
            && recovered["info"]["store_id"] == json!(f.store)
            && recovered["info"]["stored_frame_bytes"] == json!(live.output_bytes),
        "recovery changed the packed history",
    )?;

    let server = fixture::host(
        run,
        &f.local,
        f.store,
        None,
        FRAME_PACKING_TEMPORAL,
        None,
        "packing-resume.log",
    )?;
    let mut peer = server.connect()?;
    let resumed = fixture::status(&mut peer, f.store)?;
    resumed.check()?;
    ensure(
        resumed.mode == FRAME_PACKING_TEMPORAL
            && resumed.packed_layout
            && resumed.through == evidence::HEAD
            && resumed.batches == 0
            && resumed.transactions == 0
            && resumed.independent == 0
            && resumed.temporal == 0
            && resumed.output_bytes == 0,
        "the reopened anchored binding did not reset its counters or keep its layout",
    )?;
    answers.compare(&mut peer, "the reopened anchored copy")?;
    server.finish(run)?;
    let reopened_stored = fixture::stored(run, &f.local, f.store)?;
    ensure(
        reopened_stored == stored,
        "the reopened anchored copy changed its stored bytes",
    )?;
    let server = fixture::host(
        run,
        &f.local,
        f.store,
        None,
        FRAME_PACKING_OFF,
        None,
        "packing-disabled.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_OFF)
            && server.ready().compact_frames == Some(true),
        "the disabled rebind did not echo the previous compact behaviour",
    )?;
    let mut peer = server.connect()?;
    let disabled = fixture::status(&mut peer, f.store)?;
    disabled.check()?;
    ensure(
        disabled.mode == FRAME_PACKING_OFF
            && disabled.packed_layout
            && disabled.through == evidence::HEAD
            && disabled.batches == 0,
        "the disabled rebind lost the packed layout",
    )?;
    answers.compare(&mut peer, "the disabled packing rebind")?;
    server.finish(run)?;
    let disabled_stored = fixture::stored(run, &f.local, f.store)?;
    ensure(
        disabled_stored == stored,
        "the disabled policy rewrote the packed layout",
    )?;

    let dest = path_string(&Path::new(&run.session.work).join("packing-restored"))?;
    fixture::copy_store(run, &f.local, "packing-restored", &dest)?;
    let server = fixture::host(
        run,
        &dest,
        f.store,
        None,
        FRAME_PACKING_OFF,
        None,
        "packing-restored.log",
    )?;
    let mut peer = server.connect()?;
    let restored = fixture::status(&mut peer, f.store)?;
    restored.check()?;
    ensure(
        restored.mode == FRAME_PACKING_OFF
            && restored.packed_layout
            && restored.through == evidence::HEAD
            && restored.output_bytes == 0,
        "the portable restore lost the packed layout",
    )?;
    answers.compare(&mut peer, "the restored packed copy")?;
    server.finish(run)?;
    let restored_stored = fixture::stored(run, &dest, f.store)?;
    ensure(
        restored_stored == stored,
        "the restored copy holds other stored bytes",
    )?;
    Ok(Recovery {
        reopened_batches: resumed.batches,
        reopened_records: resumed.temporal,
        reopened_stored,
        disabled_stored,
        disabled_layout: disabled.packed_layout,
        restored_stored,
        restored_layout: restored.packed_layout,
    })
}
