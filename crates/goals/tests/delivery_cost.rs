//! Synthetic structural byte and delivery comparison. No timing or service claim.
#[path = "delivery_cost/cow.rs"]
mod cow;
#[path = "delivery_cost/model.rs"]
mod model;

use cow::{CowSummary, cow_summary};
use model::{
    ACK_ENTRY, DELAYS, Delay, GRANT_COMMON, GRANT_ENTRY, HOT_LIMIT, K, Metrics, OWNER_COUNTS,
    PATTERNS, PREV_LINK, Pattern, WIRE_LIMIT,
};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

const TARGET_2PB: u128 = 2_000_000_000_000_000;
const PAYLOAD_BYTES: u128 = 472;
const VALUES_PER_UPDATE: u128 = 4;
const SEVEN_DAY_SECONDS: u128 = 7 * 86_400;

fn n64(value: u128) -> u64 {
    u64::try_from(value).expect("reported integer fits JSON u64")
}

fn delay_json(delay: Delay) -> Value {
    match delay {
        Delay::Finite(d) => json!(d),
        Delay::Never => json!("never"),
    }
}

fn metrics_json(metrics: &Metrics) -> Value {
    json!({
        "positions": metrics.positions,
        "grants": metrics.grants,
        "effect_deliveries": metrics.effect_deliveries,
        "prev_link_bytes": n64(metrics.prev_link_bytes),
        "full_ordered_deliveries": n64(metrics.full_ordered_deliveries),
        "full_ordered_byte_proxy_8b_per_owner_position": n64(metrics.full_ordered_byte_proxy),
        "ack_batches_arrived": metrics.ack_batches,
        "ack_arrivals": metrics.ack_arrivals,
        "ack_clears": metrics.ack_clears,
        "ack_stale": metrics.ack_stale,
        "peak_dirty_before_ack": metrics.peak_dirty_before_ack,
        "peak_dirty_at_grant": metrics.peak_dirty_at_grant,
        "peak_dirty": metrics.peak_dirty_before_ack.max(metrics.peak_dirty_at_grant),
        "sum_dirty_at_grant": n64(metrics.sum_dirty_at_grant),
        "sum_grant_bytes": n64(metrics.sum_grant_bytes),
        "arrived_ack_bytes": n64(metrics.sum_ack_bytes),
        "peak_grant_bytes": metrics.peak_grant_bytes,
        "grants_failing_hot_2560": metrics.grants_failing_hot,
        "grants_failing_wire_2745": metrics.grants_failing_wire
    })
}

fn cow_json(summary: &CowSummary, grant: u128, positions: usize) -> Value {
    json!({
        "touched_leaf_replacements": n64(summary.leaf_replacements),
        "leaf_replacement_bytes": n64(summary.leaf_replacement_bytes),
        "distinct_internal_nodes": n64(summary.distinct_internal_nodes),
        "internal_node_bytes": n64(summary.internal_node_bytes),
        "update_bytes_sum": n64(summary.update_bytes),
        "peak_update_bytes": n64(summary.peak_update_bytes),
        "update_only_grants_failing_hot_2560": summary.update_failing_hot,
        "update_only_grants_failing_wire_2745": summary.update_failing_wire,
        "combined_total_bytes_sum": n64(
            grant * positions as u128 + summary.update_bytes
        ),
        "combined_grants_failing_hot_2560": summary.combined_failing_hot,
        "combined_grants_failing_wire_2745": summary.combined_failing_wire
    })
}

fn layout_json(n: usize) -> Value {
    let p = model::positions(n);
    let p64 = p as u64;
    let log = model::log2_n(n);
    let vector_bytes = GRANT_COMMON + 8 * n as u128;
    let marker_bytes = GRANT_COMMON + 10;
    let proof_bytes = 8 + 32 * u128::from(log);
    let cow_grant = GRANT_COMMON + proof_bytes;
    let failed = |bytes: u128, limit: u128| if bytes > limit { p64 } else { 0 };
    let cow_patterns: Vec<Value> = PATTERNS
        .iter()
        .map(|&pattern| {
            let summary = cow_summary(n, pattern, cow_grant);
            let mut value = json!({"pattern": pattern.name()});
            if let (Some(object), Value::Object(fields)) =
                (value.as_object_mut(), cow_json(&summary, cow_grant, p))
            {
                object.extend(fields);
            }
            value
        })
        .collect();
    json!({
        "owners": n,
        "grants_per_scenario": p64,
        "latest_tail_vector": {
            "formula": "64+8*N",
            "grant_bytes": n64(vector_bytes),
            "fits_hot_2560": vector_bytes <= HOT_LIMIT,
            "fits_wire_2745": vector_bytes <= WIRE_LIMIT,
            "grants_failing_hot_2560": failed(vector_bytes, HOT_LIMIT),
            "grants_failing_wire_2745": failed(vector_bytes, WIRE_LIMIT)
        },
        "owner_specific_marker_after_late_choice": {
            "formula": "64+10",
            "grant_bytes": n64(marker_bytes),
            "fits_hot_2560": marker_bytes <= HOT_LIMIT,
            "fits_wire_2745": marker_bytes <= WIRE_LIMIT,
            "grants_failing_hot_2560": failed(marker_bytes, HOT_LIMIT),
            "grants_failing_wire_2745": failed(marker_bytes, WIRE_LIMIT)
        },
        "transactional_cow_directory": {
            "root_common_bytes": GRANT_COMMON,
            "log2_n": log,
            "proof_formula": "8+32*log2(N)",
            "proof_bytes_per_owner": n64(proof_bytes),
            "proof_at_bank_optimistically_direct": true,
            "grant_formula": "64+8+32*log2(N)",
            "grant_bytes": n64(cow_grant),
            "grant_fits_hot_2560": cow_grant <= HOT_LIMIT,
            "grant_fits_wire_2745": cow_grant <= WIRE_LIMIT,
            "grants_failing_hot_2560": failed(cow_grant, HOT_LIMIT),
            "grants_failing_wire_2745": failed(cow_grant, WIRE_LIMIT),
            "leaf_or_node_bytes": 32,
            "by_pattern": cow_patterns
        }
    })
}

fn projection_workload(updates_per_eight: u128) -> Value {
    let per_window = PAYLOAD_BYTES * VALUES_PER_UPDATE * updates_per_eight;
    let windows = TARGET_2PB.div_ceil(per_window);
    let updates = updates_per_eight * windows;
    let decisions = 8 * windows;
    let non_updates = decisions - updates;
    let useful = updates * PAYLOAD_BYTES * VALUES_PER_UPDATE;
    assert!(useful >= TARGET_2PB);
    assert!(useful - per_window < TARGET_2PB);
    let effect = decisions + VALUES_PER_UPDATE * updates;
    assert_eq!(effect, 5 * updates + non_updates);
    let prev_link = PREV_LINK * effect;
    let ack = ACK_ENTRY * effect;
    let replacement_rate = prev_link.div_ceil(SEVEN_DAY_SECONDS);
    let owners: Vec<Value> = OWNER_COUNTS
        .iter()
        .map(|&n| {
            let n128 = n as u128;
            let full = n128 * decisions;
            let proxy = PREV_LINK * full;
            let state = 8 * n128;
            assert_eq!(proxy, 8 * full);
            assert_eq!(state, 8 * n128);
            json!({
                "owners": n,
                "full_ordered_deliveries": n64(full),
                "full_ordered_byte_proxy_8b_per_owner_position": n64(proxy),
                "coordinator_tail_state_bytes_8n": n64(state)
            })
        })
        .collect();
    json!({
        "updates_per_eight_positions": n64(updates_per_eight),
        "eight_position_windows": n64(windows),
        "decisions": n64(decisions),
        "updates": n64(updates),
        "non_update_decisions": n64(non_updates),
        "useful_bytes": n64(useful),
        "useful_bytes_over_2pb_target": n64(useful - TARGET_2PB),
        "effect_deliveries": n64(effect),
        "prev_link_bytes_if_retained": n64(prev_link),
        "ack_bytes_if_all_returned": n64(ack),
        "seven_day_replacement_bytes_per_second_link_only_addition": n64(replacement_rate),
        "by_owners": owners
    })
}

#[test]
fn deterministic_delivery_cost_report() {
    let mut scenarios = Vec::new();
    for &n in &OWNER_COUNTS {
        for pattern in PATTERNS {
            model::check_targets(n, pattern);
            for delay in DELAYS {
                let got = model::simulate(n, pattern, delay);
                let want = model::formula(n, pattern, delay);
                assert_eq!(
                    got, want,
                    "formula mismatch for N={n} {pattern:?} {delay:?}"
                );
                let offered = match (pattern, delay) {
                    (_, Delay::Never) => 0,
                    (Pattern::Stalled, _) => 4 * got.positions,
                    _ => got.effect_deliveries,
                };
                let sent = ACK_ENTRY * u128::from(offered);
                let mut row = json!({
                    "owners": n,
                    "pattern": pattern.name(),
                    "delay": delay_json(delay),
                    "unreturned_at_end":offered-got.ack_arrivals,
                    "offered_ack_bytes":n64(sent),
                    "ack_bytes_if_every_target_attempted_return":n64(ACK_ENTRY*u128::from(got.effect_deliveries)),
                    "sum_grant_and_ack_bytes":n64(got.sum_grant_bytes+sent),
                    "k": K
                });
                if let (Some(object), Value::Object(fields)) =
                    (row.as_object_mut(), metrics_json(&got))
                {
                    object.extend(fields);
                }
                scenarios.push(row);
            }
        }
    }
    assert_eq!(
        scenarios.len(),
        OWNER_COUNTS.len() * PATTERNS.len() * DELAYS.len()
    );

    let p256 = model::positions(256);
    let hot0 = model::simulate(256, Pattern::Hot, Delay::Finite(0));
    assert_eq!(hot0.ack_clears, 5 * p256 as u64);
    assert_eq!(hot0.sum_dirty_at_grant, 0);
    let hot1 = model::simulate(256, Pattern::Hot, Delay::Finite(1));
    assert_eq!(
        hot1.ack_clears, 0,
        "repeated hot update rejects delayed ack"
    );
    assert_eq!(hot1.ack_stale, 5 * (p256 as u64 - 1));
    assert_eq!(hot1.sum_dirty_at_grant, 5 * p256 as u128);
    let cyclic50 = model::simulate(256, Pattern::Cyclic, Delay::Finite(50));
    assert!(cyclic50.grants_failing_hot > 0);
    assert_eq!(cyclic50.grants_failing_wire, 0);
    let cyclic_never256 = model::simulate(256, Pattern::Cyclic, Delay::Never);
    assert_eq!(cyclic_never256.grants_failing_wire, 0);
    assert!(cyclic_never256.grants_failing_hot > 0);
    let cyclic_never4096 = model::simulate(4096, Pattern::Cyclic, Delay::Never);
    assert!(cyclic_never4096.grants_failing_wire > 0);

    let hot249 = model::grant_bytes(249);
    let hot250 = model::grant_bytes(250);
    let wire268 = model::grant_bytes(268);
    let wire269 = model::grant_bytes(269);
    assert!(hot249 <= HOT_LIMIT && hot250 > HOT_LIMIT);
    assert!(wire268 <= WIRE_LIMIT && wire269 > WIRE_LIMIT);
    assert_eq!((hot249, hot250, wire268, wire269), (2554, 2564, 2744, 2754));

    let layouts: Vec<Value> = OWNER_COUNTS.iter().map(|&n| layout_json(n)).collect();
    let report = json!({
        "schema": "qoredb-goals/delivery-cost/v1",
        "protocol_sha256": sha256_hex(include_bytes!("../../../docs/research/selective-delivery-protocol.md")),
        "synthetic": true,
        "promotion": false,
        "relative_promotion": false,
        "qualification_evidence": false,
        "deployment_authorized": false,
        "hardware_timing": false,
        "service_claim": false,
        "nonpromotion": true,
        "effect_delivery_identical_across_layouts": true,
        "definitions": {
            "owners": "known N=256,4096,65536; changed owner IDs fit u16; k=5 distinct owners per position",
            "positions": "(2*N).div_ceil(5); target ordinal is the zero-based position",
            "ack": "10 B (u16 owner,u64 last target) payload floor per updated owner when ACK is sent; no RPC/address/auth price; only exact current tail clears dirty",
            "dirty_grant": "64 B common + 10 B per owner whose current cumulative application ACK is outstanding after that position's arrivals",
            "delay": "publish, return ACKs for i-delay, then grant. Never and stalled owner send none. Lost attempts still cost bytes.",
            "cow_directory": "32 B per touched leaf replacement and per distinct internal ancestor per position; shared parents counted once; proof 8+32*log2(N) B at bank optimistically direct",
            "projection": "2 decimal PB=2e15 useful bytes; each update 4x472 B; one receipt owner per decision plus four entity owners on write = 5 per update and 1 otherwise"
        },
        "bounds": {
            "hot_workspace_payload_bytes": n64(HOT_LIMIT),
            "hot_formula": "65536-62464-512",
            "wire_incremental_payload_bytes": n64(WIRE_LIMIT),
            "wire_formula": "8096-5351",
            "excluded_tag_bytes": 512,
            "dirty_grant_common_bytes": n64(GRANT_COMMON),
            "dirty_grant_entry_bytes": n64(GRANT_ENTRY),
            "hot_max_dirty_that_fits": 249,
            "hot_fail_dirty": 250,
            "hot_max_bytes": n64(hot249),
            "hot_fail_bytes": n64(hot250),
            "wire_max_dirty_that_fits": 268,
            "wire_fail_dirty": 269,
            "wire_max_bytes": n64(wire268),
            "wire_fail_bytes": n64(wire269)
        },
        "layouts": layouts,
        "scenarios": scenarios,
        "projections": {
            "target_useful_bytes": n64(TARGET_2PB),
            "payload_bytes_per_value": 472,
            "values_per_update": 4,
            "workloads": [projection_workload(8), projection_workload(5)]
        }
    });
    assert_eq!(report["synthetic"], true);
    assert_eq!(report["promotion"], false);
    assert_eq!(report["qualification_evidence"], false);
    assert_eq!(report["deployment_authorized"], false);
    assert_eq!(report["hardware_timing"], false);
    assert_eq!(report["protocol_sha256"].as_str().expect("pin").len(), 64);
    assert_eq!(report["scenarios"].as_array().expect("scenarios").len(), 45);
    assert_eq!(report["layouts"].as_array().expect("layouts").len(), 3);
    let line = serde_json::to_string(&report).expect("compact delivery cost report");
    println!("\nQOREDB_DELIVERY_COST {line}");
}

#[test]
fn adjacent_exception_boundaries_are_exact() {
    assert_eq!(model::grant_bytes(249), 2_554);
    assert_eq!(model::grant_bytes(250), 2_564);
    assert_eq!(model::grant_bytes(268), 2_744);
    assert_eq!(model::grant_bytes(269), 2_754);
    assert!(model::grant_bytes(249) <= HOT_LIMIT);
    assert!(model::grant_bytes(250) > HOT_LIMIT);
    assert!(model::grant_bytes(268) <= WIRE_LIMIT);
    assert!(model::grant_bytes(269) > WIRE_LIMIT);
}
