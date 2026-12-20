//! D071: price fused native acceptance and the D047 private-root lower bound.
use super::{Result, check, invalid};
use crate::canonical::digest_of;
use serde_json::Value;

mod clock;
mod input;
mod summary;
#[cfg(test)]
mod tests;

pub(super) const LAYOUT_SPACE_SHA256: &str =
    "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6";
pub(super) const LIFECYCLE_SPACE_SHA256: &str =
    "0d3543e8692fab8334920068e49cd3c8785182dbbd0f933c24671d1c81a45fe0";

pub(super) const CHECK_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const WRITE_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
pub(super) const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];
pub(super) const VOTE_NS: [u64; 3] = [16_000, 32_000, 646_641];
pub(super) const LOCAL_NS: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub(super) const CADENCES: [u64; 3] = [1, 3, 8];
pub(super) const NATIVE_CAPS: [u64; 4] = [0, 1024, 1536, 2048];
pub(super) const PRIVATE_CAP: u64 = 0;
pub(super) const CAP_POLICIES: [(&str, u64); 5] = [
    ("scan", 0),
    ("fixed-8", 1024),
    ("fixed-12", 1536),
    ("fixed-16", 2048),
    ("adaptive", 2048),
];

pub(super) const D070_PROJECTION: u64 = 81_920;
pub(super) const D070_PER: u64 = 823_328_768;
pub(super) const D070_HOT: u64 = 2_469_986_304;
pub(super) const D070_STOCK: u64 = 213_406_816_665_600;
pub(super) const D070_SPACE: u64 = 533_517_041_664_000;
pub(super) const D070_AUDIT: u64 = 82_332_877;
pub(super) const D070_REPAIR: u64 = 117_618_396;
pub(super) const D070_ORDER: u64 = 690_905_775;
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

pub(super) const WARM_BODY_PAGE_MAX: u64 = 24_576;
pub(super) const EMBEDDED_TRAILER: u64 = 4_096;
pub(super) const WARM_MAX: u64 = 28_672;
pub(super) const TERMINAL_RECEIPT_MAX: u64 = 2_048;
pub(super) const INHERITED_VOTER_BYTES: u64 = 65_536;
pub(super) const EXTRA_BYTE_BASE: u64 = 4 * WARM_MAX + 32_768 + 8_192 + 4_096;
pub(super) const ACTIVATION_NS: u64 = 500;
pub(super) const OBSERVATION_NS: u64 = 1_000;
pub(super) const PRIVATE_STAGES: u64 = 2;
pub(super) const SUPPORT_DENOMINATOR: u128 = 800_000_000;

pub(super) fn sweep(
    layout: &serde_json::Value,
    lifecycle: &serde_json::Value,
) -> super::Result<serde_json::Value> {
    check(
        digest_of(layout)? == LAYOUT_SPACE_SHA256,
        "changed D069 layout space",
    )?;
    check(
        digest_of(lifecycle)? == LIFECYCLE_SPACE_SHA256,
        "changed D070 lifecycle space",
    )?;
    sweep_inner(layout, lifecycle)
}

fn sweep_inner(layout: &Value, lifecycle: &Value) -> Result<Value> {
    check_voter_bytes()?;
    let data = input::parse_layout(layout)?;
    let cold = input::parse_cold(lifecycle)?;
    let out = summary::build(&data, &cold)?;
    check(
        serde_json::to_vec(&out)?.len() < 1 << 20,
        "native price report exceeds 1 MiB",
    )?;
    Ok(out)
}

pub(super) fn check_voter_bytes() -> Result<()> {
    check(
        WARM_BODY_PAGE_MAX + EMBEDDED_TRAILER == WARM_MAX
            && WARM_MAX <= INHERITED_VOTER_BYTES
            && TERMINAL_RECEIPT_MAX <= INHERITED_VOTER_BYTES
            && WARM_MAX + TERMINAL_RECEIPT_MAX <= INHERITED_VOTER_BYTES,
        "warm payload or receipt exceeds inherited voter bound",
    )
}
