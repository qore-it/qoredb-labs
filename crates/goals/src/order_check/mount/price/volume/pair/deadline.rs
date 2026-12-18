use super::super::super::plan::{ceil_div, mul};
use super::*;
use crate::order_check::require;

#[derive(Clone, Copy)]
pub(super) struct Part {
    pub pairs_per_lane: u128,
    pub lanes: Option<u128>,
}

pub(super) fn part(q: u128, g: u128, total: u128, seconds: u128) -> Result<Part> {
    require(q > 0 && g > 0 && total > 0, "zero deadline input")?;
    let work = mul(seconds, BUDGET_NS)?;
    let cycle = mul(g, total)?;
    let pairs_per_lane = work / cycle;
    let pairs_needed = ceil_div(mul(q, seconds)?, mul(2, g)?)?;
    let lanes = if pairs_per_lane == 0 {
        None
    } else {
        Some(ceil_div(pairs_needed, pairs_per_lane)?)
    };
    Ok(Part {
        pairs_per_lane,
        lanes,
    })
}

pub(super) fn required(productive: u128, urgent: &Part, weekly: &Part) -> Result<Option<u128>> {
    let deadline = match (urgent.lanes, weekly.lanes) {
        (Some(a), Some(b)) => Some(a.max(b)),
        _ => None,
    };
    Ok(deadline.map(|lanes| productive.max(lanes)))
}

pub(super) fn fits(
    part: &Part,
    lanes: u128,
    q: u128,
    seconds: u128,
    per_group: u128,
) -> Result<bool> {
    let pairs = mul(lanes, part.pairs_per_lane)?;
    let capacity = mul(mul(pairs, 2)?, per_group)?;
    Ok(capacity >= mul(q, seconds)?)
}
