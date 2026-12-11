//! Per-cell failure and post-stop report assembly.

use serde_json::{Value, json};

use super::lane::Progress;
use super::options::Options;
use super::runner::{CellOutcome, CellSpec};
use super::{LaneKind, Result, lane_name, mode_name};

pub fn post_stop_report(
    result: Result<Progress>,
    measured: &Progress,
) -> (Value, bool, Option<String>) {
    match result {
        Ok(progress) => {
            let failure = progress.failure.clone();
            let value = json!({
                "audited_through": progress.audited_through,
                "pages": progress.pages,
                "events": progress.events,
                "decoded_bytes": progress.decoded_bytes,
                "service_ns": progress.service_ns,
                "peak_lag": progress.peak_lag,
                "in_flight": progress.in_flight,
                "failure": failure,
                "credited": false,
                "note": "post-stop evidence only; never credited to the measured window",
                "advanced_past_measurement": progress.audited_through.saturating_sub(measured.audited_through),
            });
            (value, failure.is_none(), failure)
        }
        Err(error) => (
            json!({
                "error": error,
                "credited": false,
                "note": "post-stop evidence only; never credited to the measured window",
            }),
            false,
            Some(error),
        ),
    }
}

pub fn failed(
    options: &Options,
    input_digest: &str,
    spec: &CellSpec,
    error: String,
) -> CellOutcome {
    let mut value = json!({
        "repeat": spec.repeat,
        "recovery_mode": mode_name(spec.mode),
        "lane": lane_name(spec.lane),
        "audit_lease": if spec.lane == LaneKind::Off { "none" } else { "reader" },
        "audit_worker": spec.lane == LaneKind::Separate,
        "off_control": spec.lane == LaneKind::Off,
        "guard": super::ORACLE_GUARD,
        "input_digest": input_digest,
        "offered_ops": options.offered_ops(),
        "completed_ops": 0,
        "committed": 0,
        "error_count": 1,
        "p99_ns": Value::Null,
        "final_head": 0,
        "oracle_ok": false,
        "bounded": false,
        "audit": {
            "audited_through": 0,
            "target_head": 0,
            "target_present": false,
            "pages": 0,
            "decoded_bytes": 0,
            "peak_lag": 0,
            "error": Value::Null,
            "service_ns": 0,
            "events": 0,
            "in_flight": false,
            "target": Value::Null,
            "lag": 0,
            "lag_to_final_head": 0,
            "debt_age": {
                "oldest_unverified_age_ns": Value::Null,
                "oldest_unverified_sequence": Value::Null,
                "peak_sampled_oldest_ns": 0,
                "samples": 0,
                "max_sample_gap_ns": 0,
                "window_end_ns": 0,
            },
            "debt_age_valid": false,
        },
        "cell": spec.label,
        "launch_index": spec.launch_index,
        "eligible": false,
        "error": error,
    });
    if let Some(arm) = spec.load
        && let Some(object) = value.as_object_mut()
    {
        object.insert("load_arm".into(), json!(arm.name()));
        object.insert("load".into(), Value::Null);
    }
    CellOutcome {
        value,
        eligible: false,
        p99_ns: None,
        input_digest: input_digest.to_string(),
    }
}
