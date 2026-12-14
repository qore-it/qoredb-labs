//! Re-price one calendar for a frozen bulk price and index price.
//!
//! Only successful writes carry index bytes: every bulk position and the two
//! committed small positions of each quartet. Aborted and read-only inputs
//! never add index work or pending bytes.

use crate::spec::{BULK_BODY, BULK_NS, Index, MIXED_STRIDE, REPLY_NS, SMALL_BODY, Spec, TURN_NS};
use qoredb_goals::{
    envelope,
    prefix_space::{Mode, Plan},
};

pub(super) fn mode(name: &str) -> Result<Mode, String> {
    match name {
        "Pipeline" => Ok(Mode::Pipeline),
        "Mixed" => Ok(Mode::Mixed),
        "Turn" => Ok(Mode::Turn),
        _ => Err(format!("unknown frozen mode {name}")),
    }
}

/// Bytes already offered at the common origin, before any wave can free them.
pub(super) fn at_origin(plan: &envelope::Plan) -> u64 {
    plan.lanes
        .iter()
        .flatten()
        .filter(|job| job.at_ns == 0)
        .map(|job| job.held_bytes)
        .sum()
}

pub(super) fn plan(
    base: &envelope::Plan,
    spec: &Spec,
    name: &str,
    bulk_ns: u64,
    index: Index,
) -> Result<Plan, String> {
    if bulk_ns != BULK_NS[0] && bulk_ns != BULK_NS[1] && bulk_ns != BULK_NS[2] {
        return Err(format!("{bulk_ns} is not a frozen bulk price"));
    }
    let mode = mode(name)?;
    let mut calendar = base.clone();
    let bulk_index = spec.index_bytes(index, BULK_BODY);
    let bulk_work = bulk_ns + spec.index_ns(index, BULK_BODY);
    let extra = spec.bulk_extra(bulk_ns);
    for job in &mut calendar.lanes[1] {
        if job.serial_ns != spec.bulk_ns[2] {
            return Err("bulk position is not at the original price".into());
        }
        job.serial_ns = bulk_work;
        job.held_bytes += bulk_index + extra;
    }
    let small_index = spec.index_bytes(index, SMALL_BODY);
    let small_work = spec.index_ns(index, SMALL_BODY);
    for (id, job) in calendar.lanes[0].iter_mut().enumerate() {
        if id % 4 < 2 {
            job.serial_ns += small_work;
            job.held_bytes += small_index;
        }
    }
    Ok(Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        calendar,
        mode,
        reply_ns: REPLY_NS,
        turn_ns: TURN_NS,
        mixed_stride: MIXED_STRIDE,
    })
}
