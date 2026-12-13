//! Negative controls run on real candidate bytes and real older states.
use serde_json::{Value, json};

use super::extent;
use super::fixture;
use super::model::{self, State, terms_of};
use super::{DOMAIN, EXTENT_BYTES, EXTENTS, HEADER_BYTES, PACKET_BYTES};

fn service_state(specs: &[extent::Spec]) -> Result<State, String> {
    let mut state = super::base(specs)?;
    for index in 0..fixture::ACTIONS {
        for intent in fixture::action(index) {
            state.apply(&intent)?;
        }
    }
    Ok(state)
}

fn candidate(cold: &[Vec<u8>], index: usize, bytes: Vec<u8>) -> Result<(), String> {
    let mut cold = cold.to_vec();
    cold[index] = bytes;
    extent::validate_prefix(&cold, EXTENTS - 1).map(|_| ())
}

fn negative(name: &str, observed: Result<(), String>) -> Value {
    let (passed, text) = match observed {
        Err(e) => (true, e),
        Ok(()) => (false, "accepted".to_string()),
    };
    json!({
        "name": name,
        "expected": "rejected",
        "passed": passed,
        "observed": text,
    })
}

fn property(name: &str, expected: &str, passed: bool, observed: String) -> Value {
    json!({
        "name": name,
        "expected": expected,
        "passed": passed,
        "observed": observed,
    })
}

pub fn run(cold: &[Vec<u8>]) -> Result<Value, String> {
    if cold.len() != EXTENTS {
        return Err(format!("controls need {EXTENTS} extents"));
    }
    let (specs, _) =
        extent::validate_prefix(cold, EXTENTS - 1).map_err(|e| format!("cold invalid: {e}"))?;
    let state = service_state(&specs)?;
    let mut oracle = super::replay_specs(&specs, &[])?;
    for i in 0..fixture::ACTIONS {
        oracle.apply_action(&fixture::action(i))?;
    }
    if state.commitment() != oracle.commitment() {
        return Err("fixture replay disagrees".into());
    }
    let withdrawal = state
        .positions
        .iter()
        .find(|r| r.verdict == model::Verdict::Policy)
        .ok_or("withdrawal missing")?;
    let stale = state.prefix(withdrawal.position - 1)?;
    let mut experiments = vec![];

    let flip_offset = 7 * PACKET_BYTES + HEADER_BYTES + 32;
    experiments.push(negative(
        "corrupt_payload_byte",
        candidate(cold, 11, extent::flip(&cold[11], flip_offset)?),
    ));
    let wrong_posting = extent::rebuild(&cold[11], |bodies| {
        bodies[3].postings[0].positions[0] += 1;
    })?;
    experiments.push(negative(
        "fresh_hash_wrong_posting_coverage",
        candidate(cold, 11, wrong_posting),
    ));
    let wrong_coverage = extent::rebuild(&cold[11], |bodies| {
        if let Some(coverage) = bodies[4].coverage.as_mut() {
            coverage.through += 1;
        }
    })?;
    experiments.push(negative(
        "fresh_hash_wrong_cumulative_coverage",
        candidate(cold, 11, wrong_coverage),
    ));
    let wrong_record = extent::rebuild(&cold[7], |bodies| {
        bodies[0].records[0].id += 1;
    })?;
    experiments.push(negative(
        "fresh_hash_wrong_record",
        candidate(cold, 7, wrong_record),
    ));
    experiments.push(negative(
        "wrong_domain",
        candidate(cold, 5, extent::retag(&cold[5], Some(DOMAIN ^ 1), None)?),
    ));
    experiments.push(negative(
        "wrong_cut",
        candidate(cold, 5, extent::retag(&cold[5], None, Some(99))?),
    ));
    experiments.push(negative(
        "prefix_hole",
        extent::validate_prefix(&cold[..7], EXTENTS - 1).map(|_| ()),
    ));
    let mut duplicate = cold.to_vec();
    duplicate[6] = cold[5].clone();
    experiments.push(negative(
        "duplicate_extent_order",
        extent::validate_prefix(&duplicate, EXTENTS - 1).map(|_| ()),
    ));
    let mut missing = cold.to_vec();
    missing[4] = vec![0u8; EXTENT_BYTES];
    experiments.push(negative(
        "unavailable_required_fragment",
        extent::validate_prefix(&missing, EXTENTS - 1).map(|_| ()),
    ));

    let stale_epoch = stale.policy.epoch;
    experiments.push(negative(
        "stale_policy_request",
        state.point(stale_epoch, state.through, 4).map(|_| ()),
    ));
    experiments.push(negative(
        "stale_restore_cannot_reverse_withdrawal",
        state.adopt(&stale),
    ));
    let stale_would = stale.point(stale.policy.epoch, stale.through, 4)?;
    if !matches!(stale_would, model::Point::Value(_)) {
        return Err("stale prefix no longer discloses withdrawn key".into());
    }
    experiments.push(negative(
        "wrong_cut_read",
        state
            .point(state.policy.epoch, state.through + 1, 1)
            .map(|_| ()),
    ));
    let withdrawn_now = state.point(state.policy.epoch, state.through, 4)?;
    if !matches!(withdrawn_now, model::Point::Withdrawn) {
        return Err("current read did not withdraw key".into());
    }
    let raw_present = specs
        .iter()
        .flat_map(|s| &s.records)
        .flat_map(|r| &r.puts)
        .any(|p| p.key == 4);
    if !raw_present {
        return Err("cold copy no longer holds the withdrawn value".into());
    }
    experiments.push(property(
        "withdrawn_access_only_not_purge",
        "access-lost-bytes-retained",
        true,
        "current read is Withdrawn; cold versions still hold key 4".into(),
    ));
    experiments.push(negative(
        "withdrawn_term_search",
        state
            .search(state.policy.epoch, state.through, &["gamma"], 5)
            .map(|_| ()),
    ));

    let absent = "nonexistentterm";
    let live_absent = state.search(state.policy.epoch, state.through, &[absent], 5)?;
    let cold_absent = oracle.search(state.policy.epoch, state.through, &[absent], 5)?;
    let scan = state
        .positions
        .iter()
        .filter(|row| {
            row.puts
                .iter()
                .any(|put| terms_of(&put.text).iter().any(|t| t == absent))
        })
        .count();
    if !live_absent.is_empty() || !cold_absent.is_empty() || scan != 0 {
        return Err("negative search was not empty".into());
    }
    experiments.push(property(
        "empty_result_verified_by_scan",
        "empty-live-and-cold-and-scan",
        true,
        "service, cold replay and generated scan all empty".into(),
    ));

    let mut broken = state.clone();
    if let Some(rows) = broken.postings.get_mut("alpha") {
        rows.pop();
    }
    let live = broken.search(broken.policy.epoch, broken.through, &["alpha"], 5)?;
    let cold_ranked = oracle.search(oracle.policy.epoch, oracle.through, &["alpha"], 5)?;
    if live == cold_ranked {
        return Err("wrong posting was not detected".into());
    }
    experiments.push(property(
        "fresh_hash_wrong_answer_detected",
        "cold-scan-detects",
        true,
        "service posting differs from cold scan".into(),
    ));

    let mut leaked = state.clone();
    leaked.apply(&fixture::private_intent(6))?;
    let leak = leaked
        .receipts
        .keys()
        .any(|id| *id >= fixture::PRIVATE_BASE);
    if !leak {
        return Err("fork leak not detected".into());
    }
    experiments.push(property(
        "private_fork_leak_detected",
        "private-id-found",
        true,
        "private receipt id found in main".into(),
    ));

    let total = experiments.len();
    let passed = experiments
        .iter()
        .filter(|e| e["passed"].as_bool() == Some(true))
        .count();
    if passed != total {
        return Err("a control did not meet its expected outcome".into());
    }
    Ok(json!({
        "schema": "qoredb-repair018/controls/v1",
        "cold_commitment": super::sha256_hex(&cold.concat()),
        "experiments": experiments,
        "total": total,
        "passed": passed,
        "physical_purge": false,
        "policy_mode": "access-loss",
        "stale_prefix": {
            "position": stale.through,
            "epoch": stale_epoch,
        },
        "withdrawal_position": withdrawal.position,
    }))
}
