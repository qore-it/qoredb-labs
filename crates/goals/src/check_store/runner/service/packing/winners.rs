//! The physical winner comparison: every installed representation must be
//! strictly smaller than the compact control, and an anchored record must save
//! the required additional bytes over its best independent body.
use super::super::{Result, ensure};
use super::control::Control;
use super::independent::Independent;
use super::temporal::Temporal;
use crate::check_store::packing as evidence;

/// The further saving an anchored record must show beyond its best independent
/// body: `max(64, ceil(len / 8))` stored bytes.
fn required(best: u64) -> u64 {
    64.max(best.div_ceil(8))
}

pub(super) fn compare(
    control: &Control,
    independent: &Independent,
    temporal: &Temporal,
) -> Result<()> {
    ensure(
        control.won.len() == independent.won.len() && control.won.len() == temporal.won.len(),
        "the three packed inventories do not cover the same transactions",
    )?;
    for (index, ((compact, body), anchored)) in control
        .won
        .iter()
        .zip(&independent.won)
        .zip(&temporal.won)
        .enumerate()
    {
        ensure(
            compact.codec == 2
                && compact.stored == evidence::compact_length(index)
                && body.stored < compact.stored,
            &format!("independent body {index} is not strictly smaller than its compact winner"),
        )?;
        if anchor(index).is_none() {
            ensure(
                anchored.stored == body.stored && anchored.digest == body.digest,
                &format!("independent record {index} changed between copies"),
            )?;
        } else {
            ensure(
                anchored.stored.saturating_add(required(body.stored)) <= body.stored,
                &format!("anchored record {index} did not save the required additional bytes"),
            )?;
            let at = index - evidence::ROWS / 2;
            ensure(
                temporal.won[at].stored == independent.won[at].stored
                    && temporal.won[at].codec == 3
                    && temporal.won[at].anchor.is_none(),
                "an anchor body differs between the independent and anchored copies",
            )?;
        }
    }
    ensure(
        temporal.stored < independent.stored && independent.stored < control.stored,
        "the stored totals do not rank the control, independent and anchored copies",
    )?;
    ensure(
        temporal.status.output_bytes == temporal.stored
            && independent.status.output_bytes == independent.stored
            && temporal.status.anchor_bytes == temporal.anchors,
        "a copy's counters disagree with its physical bytes",
    )?;
    ensure(
        control.sealed.stored_frame_bytes == control.stored
            && control.sealed.packed_frame_bytes == control.stored
            && control.status.head == evidence::HEAD
            && control.status.batches == 0,
        "the control counters disagree with its sealed and stored totals",
    )
}

fn anchor(index: usize) -> Option<u64> {
    (index % evidence::ROWS >= evidence::ROWS / 2).then(|| index as u64 - 2)
}
