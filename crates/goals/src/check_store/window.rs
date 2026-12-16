//! Code-window placement: all sixteen group masks chosen immediately (`online`)
//! and the frozen first choice of nine already sealed ranges (`window`). Every
//! expected value comes from the independent schedule replay, never the engine.
use qoredb_goals::GoalError;

mod layout;
mod observation;
mod report;
#[cfg(test)]
mod tests;

pub(crate) use layout::{Layout, Mode};
#[cfg(test)]
pub(crate) use observation::fixture;
pub(crate) use observation::{Observation, validate, validate_recorded};
pub(crate) use report::{Mask, Window};

use crate::bench_server::frame_inventory::window::{Plan, replay};
use crate::check_store::placement::{Object, RANGES, model};
use crate::check_store::tier_code;

/// The sixteen four-bit group masks one mapped transfer may choose.
pub(crate) const MASK_ROWS: usize = 16;

/// The documented planning horizon: nine already sealed ranges.
pub(crate) const WIDTH: u8 = 9;
/// One durable placement marker of the two masked modes.
pub(crate) const MARKER_BYTES: u64 = 172;
/// The three usage refusals the admission probe makes.
pub(crate) const REFUSALS: u64 = 3;
/// The conflicting explicit policy one marked binding refuses.
pub(crate) const CONFLICTS: u64 = 1;
/// Keys in a `code_placement` reply for a masked mode.
pub(crate) const FIELDS: usize = 14;
/// Keys in the legacy reply: no mask row.
pub(crate) const LEGACY_FIELDS: usize = 13;
/// Keys in one `code_window` reply.
pub(crate) const WINDOW_FIELDS: usize = 17;
/// The offline `status --code-layout` projections the observation records.
pub(crate) const STATUSES: u64 = 5;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent code window: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// The observed window width of every position: one for online, and the rolling
/// nine of a complete sealed backlog for window, shrinking at the tail.
pub(crate) fn widths(mode: Mode, backlog: u64) -> Vec<u8> {
    match mode {
        Mode::Online => vec![1; backlog as usize],
        Mode::Window => (0..backlog)
            .map(|done| u64::from(WIDTH).min(backlog - done) as u8)
            .collect(),
    }
}

pub(crate) fn lengths(objects: &[Object]) -> Vec<u64> {
    objects.iter().map(|object| object.length).collect()
}

/// The independent schedule the operator must agree with.
pub(crate) fn schedule(mode: Mode, objects: &[Object]) -> Result<Plan, GoalError> {
    let widths = widths(mode, objects.len() as u64);
    replay(mode.label(), &lengths(objects), &widths)
}

/// The role slots of one mask: role `r` lives in group `group(digest, r)`, and
/// that group takes slot `2*g + bit g of the mask`.
pub(crate) fn slots(mask: u8, digest: &[u8; 32]) -> [u8; tier_code::ROLES as usize] {
    std::array::from_fn(|role| {
        let group = tier_code::group(digest, role as u8) as usize;
        2 * group as u8 + ((mask >> group) & 1)
    })
}

/// The expected `code_placement` reply for one routed masked binding.
pub(crate) fn expected_layout(
    mode: Mode,
    plan: &Plan,
    objects: &[Object],
    store: [u8; 16],
    routed: bool,
) -> Result<Layout, GoalError> {
    ensure(
        plan.masks.len() == objects.len(),
        "the schedule does not name one mask per routed object",
    )?;
    let bytes = objects
        .iter()
        .map(|object| object.length)
        .try_fold(0u64, |total, length| total.checked_add(length))
        .ok_or_else(|| invalid("a routed byte total overflowed"))?;
    if !routed {
        return Ok(Layout {
            store_id: store,
            head: RANGES,
            external_through: 0,
            external_ranges: 0,
            external_bytes: 0,
            enabled: true,
            mode,
            durable: false,
            marker_bytes: 0,
            odd_ranges: 0,
            bucket_bytes: [0; model::BUCKETS],
            slot_bytes: [0; model::MEMBERS],
            peak_link_bytes: 0,
            mask_bytes: [0; MASK_ROWS],
        });
    }
    Ok(Layout {
        store_id: store,
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: bytes,
        enabled: true,
        mode,
        durable: true,
        marker_bytes: MARKER_BYTES,
        odd_ranges: plan.odd,
        bucket_bytes: layout::buckets(&plan.loads)?,
        slot_bytes: plan.slot_bytes,
        peak_link_bytes: plan.peak,
        mask_bytes: plan.loads,
    })
}

/// The expected `code_window` reply: a fresh bind counts every decision, a
/// rebind keeps the durable prefix and resets every counter.
pub(crate) fn expected_window(
    mode: Mode,
    plan: &Plan,
    objects: &[Object],
    store: [u8; 16],
    counted: bool,
) -> Result<Window, GoalError> {
    let widths = widths(mode, objects.len() as u64);
    ensure(
        plan.masks.len() == objects.len(),
        "the schedule does not name one mask per routed object",
    )?;
    let mut reply = Window {
        store_id: store,
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        mode: mode.label().into(),
        limit: u64::from(mode.limit()),
        decisions: 0,
        visible_ranges: 0,
        preview_ranges: 0,
        preview_bytes: 0,
        max_visible: 0,
        max_backlog: 0,
        edits: 0,
        planning_us: 0,
        max_planning_us: 0,
        last_visible: 0,
        last_mask: Mask(None),
    };
    if !counted {
        return Ok(reply);
    }
    reply.decisions = RANGES;
    reply.visible_ranges = widths.iter().map(|w| u64::from(*w)).sum();
    reply.preview_ranges = u64::from(mode.previews()) * (RANGES - 1);
    reply.preview_bytes = if mode.previews() == 1 {
        objects
            .iter()
            .skip(1)
            .map(|object| object.length)
            .try_fold(0u64, |total, length| total.checked_add(length))
            .ok_or_else(|| invalid("a preview byte total overflowed"))?
    } else {
        0
    };
    reply.max_visible = widths.iter().copied().max().map(u64::from).unwrap_or(0);
    reply.max_backlog = RANGES;
    reply.edits = plan.edits;
    reply.last_visible = u64::from(*widths.last().unwrap_or(&0));
    reply.last_mask = Mask(plan.masks.last().copied().map(u64::from));
    Ok(reply)
}
