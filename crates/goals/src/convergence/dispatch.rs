//! D065: deterministic clock envelope over the D063 scan and D064 cold controls.
use super::{Result, check};
use crate::{canonical::sha256_hex, discovery::DesignNote};
use serde_json::{Value, json};

mod clock;
mod receipt;
#[cfg(test)]
mod tests;

const FINITE_PLAN: &[u8] = include_bytes!("../../../../docs/research/finite-plan.json");
const UPSTREAM_PLAN: &[u8] = include_bytes!("../../../../docs/research/upstream-plan.json");
const FINITE_NOTE: &[u8] = include_bytes!("../../../../docs/research/finite-063.json");
const UPSTREAM_NOTE: &[u8] = include_bytes!("../../../../docs/research/upstream-064.json");
const FINITE_PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/finite-protocol.md");
const UPSTREAM_PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/upstream-protocol.md");

pub fn envelope(prices: &[u8], upstream: &[u8]) -> Result<Value> {
    let finite: DesignNote = serde_json::from_slice(FINITE_NOTE)?;
    finite.check_inputs(FINITE_PLAN, prices)?;
    let routed: DesignNote = serde_json::from_slice(UPSTREAM_NOTE)?;
    routed.check_inputs(UPSTREAM_PLAN, upstream)?;

    let fp: Value = serde_json::from_slice(FINITE_PLAN)?;
    let up: Value = serde_json::from_slice(UPSTREAM_PLAN)?;
    let pv: Value = serde_json::from_slice(prices)?;
    let uv: Value = serde_json::from_slice(upstream)?;
    receipt::validate(&fp, &up, &pv, &uv, prices)?;

    let probe = fp["probe_device_ns"]
        .as_u64()
        .ok_or_else(|| super::invalid("missing probe device"))?;
    check(probe == clock::PROBE_DEVICE_NS, "changed probe device menu")?;

    let controls = receipt::controls(&fp, &uv)?;
    let mut scenarios = vec![];
    for gbps in [50u64, 100] {
        let rows = receipt::rows(&pv, gbps)?;
        let report = clock::evaluate(&rows)?;
        let link = receipt::scan_link(&pv, gbps)?;
        let upstream_clock = receipt::upstream_clock(&uv, gbps)?;
        check_limit(
            &report.recorded,
            &link["recorded"],
            &upstream_clock["recorded"],
            probe,
        )?;
        check_limit(
            &report.submitted,
            &link["coalesced"],
            &upstream_clock["submitted"],
            probe,
        )?;
        let route_controls = receipt::scenario_controls(&fp, &uv, gbps)?;
        scenarios.push(json!({
            "gbps": gbps,
            "eligible_routes": route_controls["eligible_routes"],
            "governing_control": route_controls["governing_control"],
            "upstream_clock": upstream_clock,
            "scan": {
                "rows": report.rows,
                "persistence": report.persistence,
                "flight": report.flight,
                "dispatch": report.dispatch,
            }
        }));
    }

    let out = json!({
        "schema": "qoredb-goals/dispatch-envelope/v1",
        "qualification_evidence": false,
        "hardware_verified": false,
        "representative": false,
        "deployment_authorized": false,
        "prices_sha256": sha256_hex(prices),
        "upstream_sha256": sha256_hex(upstream),
        "finite_plan_sha256": sha256_hex(FINITE_PLAN),
        "upstream_plan_sha256": sha256_hex(UPSTREAM_PLAN),
        "finite_protocol_sha256": sha256_hex(FINITE_PROTOCOL),
        "upstream_protocol_sha256": sha256_hex(UPSTREAM_PROTOCOL),
        "axes": {
            "schedules": ["scalar", "group7"],
            "flight_ns": clock::FLIGHTS,
            "device_ns": clock::DEVICES,
            "local_pct": clock::LOCALS,
            "group_saved_rounds": clock::GROUP_SAVED_ROUNDS,
            "original_round_ns": clock::ROUND_NS,
        },
        "controls": controls,
        "scenarios": scenarios,
        "limits": [
            "Projected deterministic clock envelope; no live trace, CLI, hardware or qualification evidence.",
            "Zero local work, zero flight and zero protected time are hypothetical flags, not finite service prices.",
            "Only Reply:1 and Reply:2 pending cohorts save six round trips; bytes and caller turns are unchanged.",
            "D064 cold routes are conditional projected allocations; no common 100 Gbit/s cut cold fit exists.",
            "Exact maxima are integers; null means infeasible even at zero and the witness gives the first failure."
        ]
    });
    check(
        serde_json::to_vec(&out)?.len() <= 256 << 10,
        "dispatch envelope exceeds 256 KiB",
    )?;
    Ok(out)
}

fn check_limit(limit: &clock::Limit, d63: &Value, d64: &Value, probe: u64) -> Result<()> {
    let fits_probe = limit.max_ns.is_some_and(|ns| ns >= probe);
    let two_force = limit.max_ns.map(|ns| ns / 2);
    check(
        d63["ceiling_ns"] == json!(limit.max_ns)
            && d63["binding"] == json!(limit.first_failing_row)
            && d63["next_ns"] == json!(limit.next_ns)
            && d63["next_used_ns"] == json!(limit.witness.next_used_ns)
            && d63["used_ns"] == json!(limit.witness.last_used_ns)
            && d63["probe_fits"] == json!(fits_probe)
            && d63["second_force_ceiling_ns"] == json!(two_force)
            && d63["budget_ns"] == json!(limit.witness.budget_ns),
        "changed D063 clock boundary",
    )?;
    check(
        d64["max_ns"] == json!(limit.max_ns)
            && d64["binding"] == json!(limit.first_failing_row)
            && d64["next_ns"] == json!(limit.next_ns)
            && d64["next_used_ns"] == json!(limit.witness.next_used_ns)
            && d64["probe"] == json!(fits_probe)
            && d64["two_force_ns"] == json!(two_force)
            && d64["budget_ns"] == json!(limit.witness.budget_ns),
        "changed D064 clock control",
    )?;
    Ok(())
}
