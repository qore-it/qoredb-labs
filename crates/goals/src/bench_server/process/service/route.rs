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
