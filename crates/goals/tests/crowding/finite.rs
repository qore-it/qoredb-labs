//! Finite controls for crowding: packing cuts and small schedules.
//!
//! These are read-only abstract enumerations, not a proof for all key
//! distributions and not a hardware, qualification or deployment claim.

#[path = "finite/packing.rs"]
mod packing;
#[path = "finite/schedules.rs"]
mod schedules;

use serde_json::{Value, json};

pub fn verify() -> Value {
    json!({
        "model": "read_only_abstract_finite_control",
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "packing": packing::verify(),
        "fixed_trace": schedules::fixed_trace(),
        "adaptive": schedules::adaptive()
    })
}
