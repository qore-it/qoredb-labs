use super::super::super::plan::{ceil_div, mul};
use super::*;
use crate::order_check::require;

#[derive(Clone, Copy)]
pub struct Part {
    pub pairs_per_lane: u128,
    pub lanes: Option<u128>,
}

pub fn part(q: u128, g: u128, total: u128, seconds: u128) -> Result<Part> {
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

pub fn required(productive: u128, urgent: &Part, weekly: &Part) -> Option<u128> {
    Some(productive.max(urgent.lanes?).max(weekly.lanes?))
}

pub fn fits(part: &Part, lanes: u128, q: u128, seconds: u128, per_group: u128) -> Result<bool> {
    let pairs = mul(lanes, part.pairs_per_lane)?;
    let capacity = mul(mul(pairs, 2)?, per_group)?;
    Ok(capacity >= mul(q, seconds)?)
}
