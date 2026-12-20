//! D072 matrix and warm byte charges.
use super::prices::Expected;
use serde_json::{Value, json};

fn merge(parts: Vec<Value>) -> Value {
    let mut out = serde_json::Map::new();
    for part in parts {
        if let Value::Object(map) = part {
            out.extend(map);
        }
    }
    Value::Object(out)
}

fn expected_matrix(exp: &Expected) -> Value {
    let scopes = json!({
        "complete": {
            "optimistic_lower_bound": true,
            "separate_ledger_payload": true,
            "adjusted_extra": "row.extra",
            "online_traversal": "row.online",
            "install_stages_per_decision": 2,
        },
        "private": {
            "optimistic_lower_bound": true,
            "separate_ledger_payload": true,
            "adjusted_extra": "row.extra",
            "online_traversal": "row.online",
            "install_stages_per_decision": 2,
        },
        "rebuild": {
            "optimistic_lower_bound": false,
            "separate_ledger_payload": false,
            "adjusted_extra": 0,
            "online_traversal": "row.online",
            "install_stages_per_decision": 0,
        },
        "stream": {
            "optimistic_lower_bound": false,
            "separate_ledger_payload": false,
            "adjusted_extra": 0,
            "online_traversal": "row.online - 4H (6H to 2H per voter)",
            "install_stages_per_decision": 0,
            "verification": "all hashes and exact input checks retained",
        },
    });
    merge(vec![
        json!({
            "arms": ["complete", "private", "rebuild", "stream"],
            "control_arms": ["complete", "private"],
            "control_arms_are_optimistic_lower_bounds": true,
            "actual_hot_stock_claimed": false,
            "links": [50, 100],
            "pending": [false, true],
            "losses": ["early", "late"],
            "contexts": 4,
            "reserve_pct": 20,
            "calendars": [
                "branch-drift", "clock-only", "dispersed", "grouped",
                "growth", "link-loss", "local-floor",
            ],
        }),
        json!({
            "axes": {
                "check_ns": [500, 1000, 2000],
                "write_ns": [500, 1000, 2000],
                "bytes_ns": [4, 8, 16, 32],
                "flight_ns": [500, 1000, 1500, 2000],
            },
            "vote_ns": [16_000, 32_000, 646_641],
            "local_ns": [1_000, 2_000, 4_000, 16_000],
            "seal_period": 3,
            "rows_per_group": 14,
            "base_index_rows": 112,
            "base_index_grid_points": 1_152,
            "grid_points_per_loss": 144,
            "paired_per_group": 144,
            "groups": exp.groups.len(),
            "paired_prices": exp.paired,
            "priced_losses": exp.paired * 2,
            "vote_thresholds": exp.thresholds,
        }),
        json!({
            "transfer_bytes": 31_232,
            "rotation_bytes": 31_232,
            "order_bps": 1_083_273_391,
            "order_extra_bps": 392_367_616,
            "decisions_per_s": 12_563,
            "extra_pass_bytes": 163_840,
            "transfer_pass_bytes": 61_440,
            "combined_extra_bytes": 225_280,
            "window_elapsed_ns": 1_500,
            "window_cpu_ns": 3_000,
            "extra_flights_per_decision": 2,
            "extra_write_overhead_per_decision": 1,
        }),
        json!({
            "support_denominator": 800_000_000u64,
            "inherited_hot_cap": 65_536,
            "two_extent_bytes": 61_440,
            "hot_cap_fits": true,
            "optimistic_lower_bound_arms": ["complete", "private"],
            "application_phase_scopes": scopes,
            "close_path_sensitivity": {
                "shared_output_changed": false,
                "closed_d070_d071_outputs_unchanged": true,
                "scope": "Application-phase service price only; no measured closed-constructor conversion, live Complete close path or shared output change is claimed.",
            },
            "admission": {
                "rule": "stream scalar (pending=false), F=16000, any link positive D survives both losses with all 14 rows, CPU and cold",
                "admitted_group_count": exp.admitted_groups,
            },
            "qualification_evidence": false,
            "representative": false,
            "hardware_verified": false,
            "deployment_authorized": false,
        }),
    ])
}

fn expected_warm() -> Value {
    json!({
        "warm_body_page_max": 24_576,
        "embedded_trailer": 4_096,
        "warm_max": 28_672,
        "terminal_receipt_max": 2_048,
        "control_bytes": 512,
        "transfer_bytes": 31_232,
        "two_extents_bytes": 61_440,
        "inherited_hot_cap": 65_536,
        "two_extents_fit_inherited_hot_cap": true,
        "extra_byte_base": 159_744,
        "extra_pass_bytes": 163_840,
        "transfer_pass_bytes": 61_440,
        "combined_extra_bytes": 225_280,
        "extra_byte_law": "ceil((163840+61440)/rate) once per decision",
        "window_elapsed_ns": 1_500,
        "window_cpu_ns": 3_000,
        "vote_step_ns": [16_000, 32_000, 646_641],
        "seal_stages_ns": [1_000, 2_000, 4_000, 16_000],
        "seal_rule": "ceil(row.count/3) including final partial block",
        "install_stages_per_decision": {"complete": 2, "private": 2, "rebuild": 0, "stream": 0},
        "rotation_bytes_per_decision": 31_232,
    })
}

pub(super) fn validate_matrix(actual: &Value, exp: &Expected) -> Result<usize, String> {
    let want = expected_matrix(exp);
    if *actual != want {
        return Err("causal price matrix mismatch".into());
    }
    let mut checks = 1usize;
    for key in [
        "arms",
        "control_arms",
        "links",
        "pending",
        "losses",
        "contexts",
        "reserve_pct",
        "calendars",
        "axes",
        "vote_ns",
        "local_ns",
        "seal_period",
        "rows_per_group",
        "base_index_rows",
        "base_index_grid_points",
        "grid_points_per_loss",
        "paired_per_group",
        "groups",
        "paired_prices",
        "priced_losses",
        "vote_thresholds",
        "transfer_bytes",
        "rotation_bytes",
        "order_bps",
        "order_extra_bps",
        "decisions_per_s",
        "extra_pass_bytes",
        "transfer_pass_bytes",
        "combined_extra_bytes",
        "window_elapsed_ns",
        "window_cpu_ns",
        "extra_flights_per_decision",
        "extra_write_overhead_per_decision",
        "support_denominator",
        "inherited_hot_cap",
        "two_extent_bytes",
        "hot_cap_fits",
        "optimistic_lower_bound_arms",
        "application_phase_scopes",
        "close_path_sensitivity",
        "admission",
    ] {
        checks += 1;
        if actual.get(key) != want.get(key) {
            return Err(format!("causal price matrix field {key}"));
        }
    }
    Ok(checks)
}

pub(super) fn validate_warm(actual: &Value) -> Result<usize, String> {
    if *actual != expected_warm() {
        return Err("causal warm byte charge mismatch".into());
    }
    Ok(1)
}
