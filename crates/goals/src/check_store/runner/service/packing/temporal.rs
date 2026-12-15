//! Temporal packing: one earlier single put of the same entity in the same
//! sealed range becomes the dictionary of one codec-4 record.
use super::super::{Result, Run, ensure};
use super::answers::{self, Answers};
use super::control::Control;
use super::fixture::{self, Fixture, Won};
use crate::bench_server::protocol::{FRAME_PACKING_TEMPORAL, TIER_READ_FRAME};
use crate::check_store::packing as evidence;

pub(super) struct Temporal {
    pub status: evidence::Status,
    pub won: Vec<Won>,
    pub stored: u64,
    pub anchors: u64,
    pub spans: u64,
    pub point_bytes: u64,
    pub answers: Answers,
}

/// The exact anchor of one dependent record: the third earlier put of its key.
fn anchor(index: usize) -> Option<u64> {
    (index % evidence::ROWS >= evidence::ROWS / 2).then(|| index as u64 - 2)
}

fn placement(won: &[Won]) -> Result<()> {
    for (index, frame) in won.iter().enumerate() {
        match anchor(index) {
            None => ensure(
                frame.codec == 3 && frame.anchor.is_none(),
                "an independent record of the anchored copy is not a codec-3 body",
            )?,
            Some(seq) => ensure(
                frame.codec == 4 && frame.anchor == Some(seq),
                "a dependent record does not reference the third earlier put",
            )?,
        }
    }
    ensure(
        won.iter().filter(|frame| frame.anchor.is_some()).count() as u64
            == evidence::TEMPORAL_RECORDS,
        "the anchored copy does not hold one record per second version",
    )
}

/// The sum of the stored lengths of every referenced anchor, recomputed from
/// the physical frames rather than from the engine's counters.
fn anchors(won: &[Won]) -> Result<u64> {
    let mut total = 0u64;
    for (index, frame) in won.iter().enumerate() {
        let Some(seq) = frame.anchor else { continue };
        let at = usize::try_from(
            seq.checked_sub(1)
                .ok_or_else(|| super::super::invalid("zero anchor"))?,
        )
        .map_err(|_| super::super::invalid("anchor sequence is out of range"))?;
        let target = won
            .get(at)
            .ok_or_else(|| super::super::invalid("an anchor is outside the inventory"))?;
        ensure(
            target.codec == 3 && target.anchor.is_none(),
            "an anchor is not an independent record",
        )?;
        ensure(at < index, "an anchor is not earlier than its record")?;
        total = total
            .checked_add(target.stored)
            .ok_or_else(|| super::super::invalid("the anchor total overflowed"))?;
    }
    Ok(total)
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, control: &Control) -> Result<Temporal> {
    let server = fixture::host(
        run,
        &f.temporal,
        f.store,
        Some(&f.temporal_dir),
        FRAME_PACKING_TEMPORAL,
        Some(TIER_READ_FRAME),
        "packing-temporal.log",
    )?;
    ensure(
        server.ready().frame_packing.as_deref() == Some(FRAME_PACKING_TEMPORAL)
            && server.ready().tier_read.as_deref() == Some(TIER_READ_FRAME),
        "readiness did not echo the temporal policy and frame reads",
    )?;
    let mut peer = server.connect()?;
    fixture::wait_sealed(&mut peer, f.store)?;
    let status = fixture::status(&mut peer, f.store)?;
    status.active(FRAME_PACKING_TEMPORAL)?;
    ensure(
        status.independent == evidence::TEMPORAL_FRAMES
            && status.temporal == evidence::TEMPORAL_RECORDS
            && status.input_bytes == control.stored
            && status.output_bytes < control.stored
            && status.anchor_bytes > 0,
        "the temporal policy did not classify the sealed fixture into six and six",
    )?;
    let routed = fixture::wait_routed(&mut peer, f.store)?;

    // One dependent point must be served from exactly two authenticated spans
    // and never from a whole external object.
    let before = fixture::wait_index(&mut peer, f.store)?;
    let probe = answers::dependent(&f.view, evidence::ROWS as u64);
    ensure(
        answers::answer(&mut peer, &probe)? == control.answers.wanted(&probe)?,
        "a dependent point read changed its answer",
    )?;
    let after = fixture::reads(&mut peer, f.store)?;
    let spans = after
        .frame_reads
        .checked_sub(before.frame_reads)
        .ok_or_else(|| super::super::invalid("the frame-read counter rewound"))?;
    ensure(
        after.whole_reads == before.whole_reads
            && after.whole_bytes == before.whole_bytes
            && spans == 2,
        "a dependent point read did not use exactly two verified spans",
    )?;

    let answers = answers::capture(&f.view, &mut peer)?;
    server.finish(run)?;

    let won = fixture::inspect(&f.temporal_dir, f.store)?;
    placement(&won)?;
    let stored = fixture::total(&won)?;
    let anchors = anchors(&won)?;
    let point_bytes = won[0].stored + won[3].stored;
    ensure(
        after.frame_bytes.checked_sub(before.frame_bytes) == Some(point_bytes),
        "dependent read did not charge the exact recorded anchor and child",
    )?;
    ensure(
        stored == status.output_bytes && stored == routed.frame_bytes && stored < control.stored,
        "the temporal stored bytes differ from their counters or the control",
    )?;
    ensure(
        anchors == status.anchor_bytes && anchors > 0,
        "the referenced anchor total differs from the reported charge",
    )?;
    ensure(
        won.iter()
            .enumerate()
            .filter(|(index, _)| anchor(*index).is_some())
            .all(|(index, frame)| frame.stored < control.won[index].stored),
        "an anchored record did not stay smaller than its compact winner",
    )?;
    Ok(Temporal {
        status,
        won,
        stored,
        anchors,
        spans,
        point_bytes,
        answers,
    })
}
