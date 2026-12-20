//! D072: price application-phase handoff on D069 Base Index work and D070 Frontier cold.
use super::{Result, check, invalid, upstream};
use crate::canonical::{digest_of, sha256_hex};
use serde_json::Value;

pub(super) mod address;
mod clock;
mod cold;
mod input;
pub mod portfolio;
mod summary;
#[cfg(test)]
mod tests;

pub const SCHEMA: &str = "qoredb-goals/causal-prices/v1";
pub(super) const LAYOUT_SPACE_SHA256: &str =
    "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6";
pub(super) const PRICES_SHA256: &str =
    "4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322";

pub(super) const CHECK_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const WRITE_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
pub(super) const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];
pub(super) const VOTE_NS: [u64; 3] = [16_000, 32_000, 646_641];
pub(super) const LOCAL_NS: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub(super) const SEAL_PERIOD: u64 = 3;
pub(super) const CONTEXTS: u64 = 4;
pub(super) const RESERVE_PCT: u64 = 20;

pub(super) const WARM_BODY_PAGE_MAX: u64 = 24_576;
pub(super) const EMBEDDED_TRAILER: u64 = 4_096;
pub(super) const WARM_MAX: u64 = 28_672;
pub(super) const TERMINAL_RECEIPT_MAX: u64 = 2_048;
pub(super) const CONTROL_BYTES: u64 = 512;
pub(super) const TRANSFER_BYTES: u64 = 31_232;
pub(super) const EXTENT_BYTES: u64 = 30_720;
pub(super) const INHERITED_HOT_CAP: u64 = 65_536;
pub(super) const EXTRA_BYTE_BASE: u64 = 159_744;
pub(super) const PASS_BYTES: u64 = 163_840;
pub(super) const TRANSFER_PASSES: u64 = 61_440;
pub(super) const COMBINED_EXTRA_BYTES: u64 = 225_280;
pub(super) const ROTATION_BYTES: u64 = 31_232;
pub(super) const WINDOW_ELAPSED_NS: u64 = 1_500;
pub(super) const WINDOW_CPU_NS: u64 = 3_000;
pub(super) const SUPPORT_DENOMINATOR: u128 = 800_000_000;

pub(super) const D070_PROJECTION: u64 = 81_920;
pub(super) const D070_PER: u64 = 823_328_768;
pub(super) const D070_HOT: u64 = 2_469_986_304;
pub(super) const D070_STOCK: u64 = 213_406_816_665_600;
pub(super) const D070_SPACE: u64 = 533_517_041_664_000;
pub(super) const D070_AUDIT: u64 = 82_332_877;
pub(super) const D070_REPAIR: u64 = 117_618_396;
pub(super) const D070_ORDER: u64 = 690_905_775;
pub(super) const D070_ORDER_BPS: u64 = 1_083_273_391;
pub(super) const DECISIONS_PER_S: u64 = 12_563;
pub(super) const ORDER_EXTRA_BPS: u64 = 392_367_616;
pub(super) const D070_SEARCH: u64 = 835_584_000;
pub(super) const D070_CALENDARS: [&str; 7] = [
    "branch-drift",
    "clock-only",
    "dispersed",
    "grouped",
    "growth",
    "link-loss",
    "local-floor",
];

pub(super) fn sweep(layout: &serde_json::Value, priced: &[u8]) -> super::Result<serde_json::Value> {
    check(
        digest_of(layout)? == LAYOUT_SPACE_SHA256,
        "changed D069 layout space",
    )?;
    check(
        sha256_hex(priced) == PRICES_SHA256,
        "changed D063 priced report",
    )?;
    sweep_inner(layout, priced)
}

fn sweep_inner(layout: &Value, priced: &[u8]) -> Result<Value> {
    check_voter_bytes()?;
    let data = input::parse_layout(layout)?;
    let cold = cold::reprice(priced)?;
    let out = summary::build(&data, &cold)?;
    check(
        serde_json::to_vec(&out)?.len() < 512 << 10,
        "causal price report exceeds 512 KiB",
    )?;
    Ok(out)
}

pub(super) fn check_voter_bytes() -> Result<()> {
    check(
        WARM_BODY_PAGE_MAX + EMBEDDED_TRAILER == WARM_MAX
            && WARM_MAX + TERMINAL_RECEIPT_MAX == EXTENT_BYTES
            && WARM_MAX + TERMINAL_RECEIPT_MAX + CONTROL_BYTES == TRANSFER_BYTES
            && TRANSFER_BYTES == ROTATION_BYTES
            && 2 * EXTENT_BYTES <= INHERITED_HOT_CAP
            && 4 * WARM_MAX + 32_768 + 8_192 + 4_096 == EXTRA_BYTE_BASE
            && EXTRA_BYTE_BASE + 2 * 2_048 == PASS_BYTES
            && PASS_BYTES + TRANSFER_PASSES == COMBINED_EXTRA_BYTES
            && u128::from(ROTATION_BYTES) * u128::from(DECISIONS_PER_S)
                == u128::from(ORDER_EXTRA_BPS)
            && D070_ORDER + ORDER_EXTRA_BPS == D070_ORDER_BPS,
        "invalid inherited voter or handoff bytes",
    )?;
    Ok(())
}
