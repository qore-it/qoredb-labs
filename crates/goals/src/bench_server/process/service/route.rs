//! Route admission for one serving start: policy spellings and their tier.
use qoredb_goals::GoalError;

use super::super::super::protocol::{FRAME_PACKING_OFF, frame_packing_mode};

/// Reject an unknown policy, a route without its directory and a directory
/// without its route. A local binding keeps every sealed range in the file.
pub(super) fn packing(
    mode: &str,
    route: Option<&str>,
    externally_routed: bool,
) -> Result<(), GoalError> {
    if !frame_packing_mode(mode) {
        return Err(GoalError::Invalid(
            "frame packing must be off, independent, temporal, planned or adaptive".into(),
        ));
    }
    let routed = match route {
        Some("dir" | "pool" | "code") => true,
        Some("local") => false,
        _ => {
            return Err(GoalError::Invalid(
                "frame packing route must be code, pool, dir or local".into(),
            ));
        }
    };
    if routed != externally_routed {
        return Err(GoalError::Invalid(
            "a local frame-packing binding takes no tier directory and a routed one needs it"
                .into(),
        ));
    }
    Ok(())
}

/// The flag one requested policy appends, or none for the disabled policy.
pub(super) fn flag(mode: &str) -> Option<&str> {
    (mode != FRAME_PACKING_OFF).then_some(mode)
}

/// A proof binding always reads an externally routed prefix; the optional
/// packing policy itself is validated with its route above.
pub(super) fn proofs(route: &str, externally_routed: bool) -> Result<(), GoalError> {
    if !matches!(route, "dir" | "pool" | "code") || !externally_routed {
        return Err(GoalError::Invalid(
            "proof sharing requires the code, pool or dir route with its tier directory".into(),
        ));
    }
    Ok(())
}

/// A coded placement policy needs the coded route; the policy spelling itself
/// is the operator's: reject it here rather than start a child that will.
pub(super) fn code_placement(mode: &str, coded: bool) -> Result<(), GoalError> {
    if !super::super::super::protocol::code_placement_mode(mode) {
        return Err(GoalError::Invalid(
            "code placement must be digest, cycle, balanced, online or window".into(),
        ));
    }
    if !coded {
        return Err(GoalError::Invalid(
            "code placement requires the coded route".into(),
        ));
    }
    Ok(())
}
