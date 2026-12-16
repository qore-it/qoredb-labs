//! Temporal greed over the same chain: the first legal reference is installed
//! and the last version cannot chain onto it.
use super::super::super::{Result, Run, ensure};
use super::answers;
use super::control::Control;
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{FRAME_PACKING_TEMPORAL, TIER_READ_FRAME};
use crate::check_store::packing_plan::ROWS;

pub(super) struct First {
    pub lengths: [u64; ROWS],
    pub stored: u64,
    pub digest: [u8; 32],
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<First> {
    let server = fixture::host(
        run,
        &f.temporal,
        f.store,
        Some(&f.dirs[2]),
        FRAME_PACKING_TEMPORAL,
        Some(TIER_READ_FRAME),
        "plan-temporal.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_TEMPORAL),
        "readiness did not echo the temporal policy",
    )?;
    let mut peer = server.connect()?;
    for n in 4..=fixture::HEAD {
        f.append(&mut peer, n)?;
    }
    fixture::wait_sealed(&mut peer, f.store)?;
    fixture::wait_routed(&mut peer, f.store)?;
    let status = fixture::status(&mut peer)?;
    ensure(
        status.mode == FRAME_PACKING_TEMPORAL
            && status.packed_layout
            && status.through == fixture::THROUGH
            && status.batches == fixture::RANGES
            && status.transactions == fixture::THROUGH
            && status.independent == 2
            && status.temporal == 1
            && status.unchanged == 0
            && status.anchor_bytes == control.dense_lengths[0]
            && status.input_bytes == control.compact_stored,
        "the temporal policy did not install the first link only",
    )?;
    answers::capture(f, &mut peer)?;
    server.finish(run)?;

    let won = fixture::inspect(&f.dirs[2], f.store)?;
    ensure(
        won[0].codec == 3
            && won[0].anchor.is_none()
            && won[1].codec == 4
            && won[1].anchor == Some(1)
            && won[2].codec == 3
            && won[2].anchor.is_none(),
        "temporal greed did not reference exactly the second version",
    )?;
    let lengths = fixture::lengths(&won)?;
    ensure(
        won[0].digest == control.dense_digests[0]
            && won[2].digest == control.dense_digests[2]
            && lengths[1] < control.dense_lengths[1],
        "temporal greed changed a version it must keep independent",
    )?;
    let stored = fixture::total(&won)?;
    ensure(
        stored == status.output_bytes && stored < control.dense_stored,
        "the temporal bytes disagree with their counters or the control",
    )?;
    Ok(First {
        lengths,
        stored,
        digest: won[1].digest,
    })
}
