//! Bounded finite controls for ballast: saturated-core orientations and
//! old-leaf transcript counts.
//!
//! Read-only abstract enumerations; not a proof for all graphs, a hardware,
//! qualification or deployment claim.

#[path = "finite/graph.rs"]
mod graph;
#[path = "finite/transcript.rs"]
mod transcript;

use serde_json::{Value, json};

pub fn verify() -> Value {
    json!({
        "model": "read_only_abstract_finite_control",
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "orientation": graph::verify(),
        "transcript": transcript::verify()
    })
}
