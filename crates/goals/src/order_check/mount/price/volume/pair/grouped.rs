use super::super::super::plan::{add, ceil_div, mul, sub};
use super::deadline::{self, Part};
use super::*;
use crate::order_check::require;
use serde_json::json;

pub(super) fn extra(q: u128, guarded: u128, g: u128, m: u128) -> Result<u128> {
    require(m > 0 && m <= g, "invalid grouped member count")?;
    ceil_div(mul(mul(q, guarded)?, sub(g, m)?)?, m)
}

pub(super) struct Input<'a> {
    pub q: u128,
    pub traffic: u128,
    pub free: Option<u128>,
    pub g: u128,
    pub guarded: u128,
    pub lanes: Option<u128>,
    pub urgent: &'a Part,
    pub weekly: &'a Part,
}

impl Input<'_> {
    fn fits(&self, m: u128) -> Result<bool> {
        let total = add(self.traffic, extra(self.q, self.guarded, self.g, m)?)?;
        if !self.free.is_some_and(|room| total <= room) {
            return Ok(false);
        }
        let Some(lanes) = self.lanes else {
            return Ok(false);
        };
        Ok(
            deadline::fits(self.urgent, lanes, self.q, URGENT_SECONDS, m)?
                && deadline::fits(self.weekly, lanes, self.q, WEEKLY_SECONDS, m)?,
        )
    }
}

pub(super) fn evaluate(input: &Input<'_>) -> Result<Value> {
    let dispersed = input.fits(1)?;
    let (min_m, extra_bps, free_after, neighbor, neighbor_extra, neighbor_fit) =
        if input.lanes.is_none() || !input.fits(input.g)? {
            (None, None, None, None, None, None)
        } else {
            let mut lo = 1u128;
            let mut hi = input.g;
            while lo < hi {
                let mid = (lo + hi) / 2;
                if input.fits(mid)? {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            let charge = extra(input.q, input.guarded, input.g, lo)?;
            let total = add(input.traffic, charge)?;
            let after = input.free.and_then(|room| room.checked_sub(total));
            let (nm, ne, nf) = if lo > 1 {
                let nm = lo - 1;
                let ne = extra(input.q, input.guarded, input.g, nm)?;
                let nf = input.fits(nm)?;
                require(!nf, "grouped neighbor also fits")?;
                (Some(nm), Some(ne), Some(nf))
            } else {
                (None, None, None)
            };
            (Some(lo), Some(charge), after, nm, ne, nf)
        };
    Ok(json!({
        "min_members": opt_u64(min_m)?,
        "extra_bps": opt_u64(extra_bps)?,
        "free_after_bps": opt_u64(free_after)?,
        "neighbor_members": opt_u64(neighbor)?,
        "neighbor_extra_bps": opt_u64(neighbor_extra)?,
        "neighbor_fit": neighbor_fit,
        "dispersed_fit": dispersed,
    }))
}
