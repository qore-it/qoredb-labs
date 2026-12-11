use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::{AssessmentOutcome, FLOOR_LOGICAL_RETAINED_BYTES, GoalError, qoredb_gate};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Screen {
    screen: String,
    claim: String,
    logical_vs_physical: ObservedBytes,
    ok: bool,
}

#[derive(Deserialize)]
struct ObservedBytes {
    logical_payload_bytes: u64,
    stored_frame_bytes: u64,
}

#[derive(Serialize)]
pub struct Receipt {
    pub gate: String,
    pub outcome: AssessmentOutcome,
    pub reason: &'static str,
    pub report_sha256: String,
    pub screen_reported_ok: bool,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
    pub below_capacity_floor: bool,
}

pub fn assess(bytes: &[u8]) -> Result<Receipt, GoalError> {
    let screen: Screen = serde_json::from_slice(bytes)?;
    if screen.screen != "reduced-synthetic" || screen.claim != "none" {
        return Err(GoalError::Invalid(
            "not a reduced QoreDB screen with claim=none".into(),
        ));
    }
    Ok(Receipt {
        gate: qoredb_gate().id(),
        outcome: AssessmentOutcome::Refuted,
        reason: "synthetic_screen",
        report_sha256: sha256_hex(bytes),
        screen_reported_ok: screen.ok,
        logical_payload_bytes: screen.logical_vs_physical.logical_payload_bytes,
        stored_frame_bytes: screen.logical_vs_physical.stored_frame_bytes,
        below_capacity_floor: screen.logical_vs_physical.logical_payload_bytes
            < FLOOR_LOGICAL_RETAINED_BYTES,
    })
}
