use crate::order_check::{Result, bad, require};
use qoredb_goals::canonical::sha256_hex;
pub(super) use qoredb_goals::frontier_space::Plan;

pub(super) const PIN: &str = "cacdbb80c7f175fe5985047b741766d0edf7951eb7d8dc7407e072f33b5d81f7";
pub(super) const SIZES: [u128; 2] = [2, 10];

pub(super) fn load(bytes: &[u8]) -> Result<Plan> {
    require(sha256_hex(bytes) == PIN, "changed Frontier budget")?;
    let plan = Plan::parse(bytes)?;
    require(
        SIZES.iter().all(|pb| plan.sizes_pb.contains(pb)),
        "unknown inventory",
    )?;
    Ok(plan)
}

pub(super) fn add(a: u128, b: u128) -> Result<u128> {
    a.checked_add(b).ok_or_else(|| bad("price sum overflow"))
}

pub(super) fn sub(a: u128, b: u128) -> Result<u128> {
    a.checked_sub(b)
        .ok_or_else(|| bad("price subtraction underflow"))
}

pub(super) fn mul(a: u128, b: u128) -> Result<u128> {
    a.checked_mul(b)
        .ok_or_else(|| bad("price product overflow"))
}

pub(super) fn sum(values: &[u128]) -> Result<u128> {
    values.iter().copied().try_fold(0, add)
}

pub(super) fn ceil_div(a: u128, b: u128) -> Result<u128> {
    require(b > 0, "zero price divisor")?;
    Ok(a.div_ceil(b))
}

pub(super) fn guarded(bytes: u128) -> Result<u128> {
    ceil_div(mul(bytes, 4160)?, 4096)
}

pub(super) fn cold_guard(bytes: u128) -> Result<u128> {
    let extra = ceil_div(mul(bytes, 16)?, 4096)?;
    guarded(add(bytes, extra)?)
}

pub(super) fn capacity(bps_pb: u128, pb: u128, reserve_pct: u128, ppm: u128) -> u128 {
    // The pinned capacities are whole multiples of a million after reserve.
    let unit = bps_pb * pb * (100 - reserve_pct) / 100_000_000;
    unit.saturating_mul(ppm)
}

pub(super) fn slow_capacity(link: u128, slow_pct: u128) -> u128 {
    (link / 100) * slow_pct + (link % 100) * slow_pct / 100
}
