//! D040 single-edge relay sensitivity. Sensitivity only, never hardware.
use super::super::super::pricing::arithmetic::{Res, add, capacity, fraction, rate, require};
use super::case::Case;
use super::prior::Prior;
use qoredb_goals::GoalError;

/// What one degraded directed cross-group edge projects at 1.5x provision.
pub(super) struct Relay {
    pub fits: bool,
    pub bytes: u64,
    pub extra: u64,
    pub group: u64,
    pub group_overloaded: bool,
    pub other_over: bool,
}

/// A single impaired edge and a whole slow group are separate failure classes.
pub(super) fn assess(case: &Case, prior: &Prior, shared: u64) -> Res<Relay> {
    let fast = capacity(
        fraction(prior.link_budget, 6, 5, "relay nominal provision")?,
        prior.history,
        prior.logical,
        prior.repair_seconds,
    )?;
    let slow = capacity(
        fraction(prior.link_budget, 3, 10, "relay quarter provision")?,
        prior.history,
        prior.logical,
        prior.repair_seconds,
    )?;
    let shared_limit = fraction(prior.shared_budget, 6, 5, "relay shared provision")?;
    require(fast > 0 && slow > 0, "the relay window must be positive")?;

    let target = group_index(case.target)?;
    let held = group_index(case.held)?;
    let cols = 2 * target..2 * target + 2;
    let mut group = 0u64;
    let mut excess = 0u64;
    let mut both_short = 0u64;
    for src in 0..8 {
        if src / 2 == held || src / 2 == target {
            continue;
        }
        if src % 2 == 0 {
            group = group.max(add(
                &[
                    case.links[src][cols.start],
                    case.links[src][cols.start + 1],
                    case.links[src + 1][cols.start],
                    case.links[src + 1][cols.start + 1],
                ],
                "relayed group traffic",
            )?);
        }
        for dst in cols.clone() {
            let load = case.links[src][dst];
            let send = fast.saturating_sub(case.links[src ^ 1][dst]);
            let receive = fast.saturating_sub(case.links[src][dst ^ 1]);
            excess = excess.max(load.saturating_sub(slow));
            both_short = both_short.max(
                load.saturating_sub(slow)
                    .saturating_sub(send)
                    .saturating_sub(receive),
            );
        }
    }

    let group_overloaded = group.div_ceil(4) > slow;
    let other_over = case.peak > fast;
    let bytes = excess;
    let extra = rate(bytes, prior.history, prior.logical, prior.repair_seconds)?;
    let after = add(&[shared, extra], "relayed shared rate")?;
    let fits = !other_over && after <= shared_limit && both_short == 0;
    Ok(Relay {
        fits,
        bytes,
        extra,
        group,
        group_overloaded,
        other_over,
    })
}

fn group_index(value: u64) -> Res<usize> {
    usize::try_from(value)
        .map_err(|_| GoalError::Invalid("group index does not fit a slot index".into()))
}
