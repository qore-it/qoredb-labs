//! Rollover evidence: flat selector paid control and persistent radix selector.

use super::control::{CAP_ORDINAL_MAX, CAP_SLOTS, CappedMap};
use super::directory::{DOMAIN, RUN_SIZE, Work};
use super::faults;
use super::growth;
use super::support::{Checks, early_token, expected_view, records};
use super::tree_report;
use serde_json::{Value, json};

pub fn build(protocol_sha: &str) -> Value {
    let all = records();
    assert_eq!(all.len(), 12);
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let early_token_bytes = early_token().encode();
    let mut checks = Checks::default();
    let mut build_work = Work::default();
    let mut verify_work = Work::default();

    let result = growth::run(root, &all, &mut checks, &mut build_work, &mut verify_work);
    let mut final_store = result.final_store;
    let old_path = result.old_path;
    let growth = result.growth;
    let fault = faults::run(root, &all, &mut final_store, &mut checks, &mut verify_work);

    let head = final_store.head();
    let final_selector_bytes = final_store.selector.encode().len() as u64;
    let final_data_bytes: u64 = final_store
        .selector
        .units
        .iter()
        .map(|desc| desc.bytes)
        .sum();
    let final_formats: Vec<&str> = final_store
        .selector
        .units
        .iter()
        .map(|desc| desc.format.name())
        .collect();
    let early_view = expected_view(&all, 2);
    let head_view = expected_view(&all, head.0 as usize);
    assert_ne!(early_view, head_view);
    let total_selector_rewrite_copies = growth
        .iter()
        .map(|row| row["selector_bytes"].as_u64().unwrap())
        .sum::<u64>();

    let flat_control = json!({
        "selector_kind": "flat-full-rewrite",
        "description": "paid control: flat selector rewrites every entry on each revision",
        "model": {
            "run_size": RUN_SIZE,
            "units": final_store.selector.units.len(),
            "records": head.0,
            "selector_revision": final_store.revision,
            "formats": final_formats,
            "selector_bytes": final_selector_bytes,
            "data_bytes": final_data_bytes,
            "token_bytes_len": early_token_bytes.len(),
            "early_pin_through": 2,
            "early_pin_view": early_view,
            "head_view": head_view,
            "selected_paths": final_store.selector.units.iter().map(|desc| desc.path.clone()).collect::<Vec<_>>(),
            "replaced_predecessor_retired": !root.join(&old_path).exists()
        },
        "checks": checks,
        "work": {
            "build_and_select": build_work,
            "verification": verify_work
        },
        "growth": growth,
        "growth_selector_bytes_sum": total_selector_rewrite_copies,
        "request_lookup": {
            "early": fault.early_lookup,
            "late": fault.late_lookup
        },
        "counterexamples": {
            "capped_map": {
                "slots": CAP_SLOTS,
                "fixed_ordinal_max": CAP_ORDINAL_MAX,
                "fixed_bytes": CappedMap::fixed_bytes(),
                "full_at_segment": CAP_SLOTS,
                "alias_at_segment": "256",
                "requires_new_map_or_rewrite": true
            },
            "variable_width": {
                "lengths": {"127": 1, "128": 2, "16383": 2, "16384": 3},
                "order_preserved": true,
                "overlong_rejected": true,
                "overflow_rejected": true
            },
            "beyond_u64": {
                "segment_ordinal": fault.beyond.0.to_string(),
                "encoded_bytes": fault.beyond_bytes_len,
                "roundtrip": true,
                "route": "checked segment arithmetic",
                "resume_refusal": "stale-token",
                "capped_refusal": "fixed-ordinal-alias",
                "existing_client_claim": false
            }
        },
        "limits": {
            "selector_growth": "flat selector rewrites every entry per revision; paid control",
            "cold_start": "pointer plus selected selector and addressed units only, no directory scan",
            "hidden_id_cost": "request lookup scans addressed units until found; no free index",
            "fixed_root_control": "four fixed slots and one-byte ordinals refuse growth at segment 4",
            "token": "domain plus logical next ordinal; no path, device, format or generation",
            "oracle": "expected records are harness oracle, not a runtime directory or lookup channel",
            "scope": "synthetic file model; no hardware timing, qualification or deployment claim"
        }
    });
    let tree = tree_report::build();

    json!({
        "schema": "qoredb-reference/rollover/v1",
        "protocol_sha256": protocol_sha,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "domain": DOMAIN,
        "flat_control": flat_control,
        "tree_selector": tree,
        "limits": {
            "selector_versions": {
                "flat_control": "full-entry rewrite; 4 units do not exceed fixed-map capacity",
                "tree_selector": "persistent radix path copies; 256 added units, four root-level increases"
            },
            "first_fixed_map_refusal_segment": CAP_SLOTS,
            "scope": "synthetic file model; no hardware timing, qualification or deployment claim"
        }
    })
}
