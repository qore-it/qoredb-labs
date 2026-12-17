//! Compare renewal schedules using measured media, not qualification evidence.
pub(super) mod arithmetic;
mod arm;
mod plans;
mod report;

#[cfg(test)]
mod tests;

use arithmetic::Res;
use arm::Arm;
use plans::Prices;

/// Measured bytes and timings one renewal charges. Every field is unsigned.
pub(super) struct Input {
    /// One catalog root record. Includes the 173-byte root value.
    pub root_bytes: u64,
    /// Sum of every per-extent route record, each already carrying its inclusion path.
    pub route_bytes: u64,
    /// Sum of `40 + 32*occupied` over every unit's witness.
    pub witness_bytes: u64,
    /// One open's boundary route lookups. Zero for the direct four-group layout.
    pub cold_route_bytes: u64,
    /// Additional uncached routing over every sparse frame, anchors included.
    pub point_route_bytes: u64,
    /// The route row on the first unit.
    pub first_route_bytes: u64,
    /// The witness on the first unit.
    pub first_witness_bytes: u64,
    /// One group's whole prefix file payload.
    pub first_target_bytes: u64,
    /// One prefix QFE1 walk.
    pub first_record_bytes: u64,
    /// Extra bytes on the busiest direct link of the measured restart before reissue.
    pub first_peak_bytes: u64,
    pub control_target_bytes: u64,
    pub control_peak: u64,
    pub table_keys_bytes: u64,
    pub full_us: u64,
    /// Real store length growth. Reported separately, never charged to a channel.
    pub catalog_added_bytes: u64,
    /// Initial creditless whole validation.
    pub install_read_bytes: u64,
    /// One measured open.
    pub restart_us: u64,
    /// One measured repair step.
    pub repair_us: u64,
}

pub(super) fn assess(
    baseline: &serde_json::Value,
    input: &Input,
) -> Result<serde_json::Value, qoredb_goals::GoalError> {
    let arm = Arm::load(baseline)?;
    check(input, &arm)?;
    let prices: Prices = plans::price(&arm, input)?;
    report::render(&arm, input, &prices)
}

/// Reject a measured input that cannot describe this arm's directory.
fn check(input: &Input, arm: &Arm) -> Res<()> {
    arithmetic::require(
        input.root_bytes > 0,
        "one authenticated root record is required",
    )?;
    arithmetic::require(
        input.route_bytes > 0 && input.witness_bytes > 0,
        "at least one extent route record and one unit witness are required",
    )?;
    arithmetic::require(
        input.first_route_bytes > 0 && input.first_route_bytes <= input.route_bytes,
        "the first unit's route row is outside the extent directory",
    )?;
    arithmetic::require(
        input.first_witness_bytes > 0 && input.first_witness_bytes <= input.witness_bytes,
        "the first unit's witness is outside the witness total",
    )?;
    arithmetic::require(
        input.first_target_bytes > 0 && input.first_target_bytes <= arm.group_bytes,
        "one group's prefix payload exceeds the whole group file",
    )?;
    arithmetic::require(
        input.first_record_bytes > 0 && input.first_record_bytes <= arm.repair.cold_record,
        "one prefix record walk exceeds the whole record walk",
    )?;
    arithmetic::require(
        input.control_peak >= arm.control.peak
            && input.control_target_bytes > 0
            && input.control_target_bytes <= arm.control.group_bytes
            && input.table_keys_bytes > 0,
        "inconsistent ordinary target, link or directory keys",
    )?;
    arithmetic::require(
        input.install_read_bytes > 0,
        "the creditless whole validation must be priced",
    )?;
    arithmetic::require(
        input.restart_us > 0 && input.repair_us > 0 && input.full_us > 0,
        "measured restart and repair time must be positive",
    )?;
    if arm.groups > 4 {
        arithmetic::require(
            input.cold_route_bytes > 0,
            "a shared directory charges two boundary lookups on every open",
        )?;
        arithmetic::require(
            input.point_route_bytes > 0,
            "a shared directory charges routing on every sparse point",
        )?;
    }
    Ok(())
}
