//! Review validation, observation comparison and deterministic deployment bytes.
use crate::check_store::process::Meter;
use qoredb_goals::GoalError;
use qoredb_goals::canonical::{is_sha256, sha256_hex};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

use super::evidence::{self, EvidenceBundle, array, text};
use super::{ARMS, EVIDENCE_SCHEMA, REVIEW_SCHEMA, SCHEMA, fail, parse_json};

mod mapping;
mod observe;

pub(super) use mapping::control_mapping;
use observe::Obs;

const OBSERVATIONS: [&str; 4] = [
    "One generated D026 local reference history, its live arms and independent restore verification are observed.",
    "Arm order and names are Native, Renewable and Learned; domain, seed, seal and head identifiers are bound per arm.",
    "Mixed ACK/deadline metrics, recovery, refusal, branches, range, search, subscription, retry, automatic actions, rollback and cost are stored evidence observations.",
    "Review modeled controls are executable mechanism projections only; empty mappings preserve no-fit and never claim candidate qualification.",
];
const GAPS: [&str; 8] = [
    "full_candidate_qualification_not_claimed",
    "synthetic_local_history_not_representative",
    "multi_pb_floor_not_established",
    "energy_not_measured",
    "independent_site_or_power_loss_not_exercised",
    "production_slos_and_fleet_economics_unestablished",
    "modeled_controls_are_executable_mechanism_projections_only",
    "no_attestation_or_human_review_claim",
];

pub(super) struct Built {
    pub(super) bytes: Vec<u8>,
    pub(super) value: Value,
}

fn rejects_claims(value: &Value, label: &str) -> Result<(), GoalError> {
    let map = value
        .as_object()
        .ok_or_else(|| fail(format!("{label}: expected object")))?;
    for (key, field) in map {
        let lower = key.to_ascii_lowercase();
        if (lower.contains("qualif") || lower == "qualified") && field.as_bool() == Some(true) {
            return Err(fail(format!(
                "{label} claims qualification or review acceptance"
            )));
        }
    }
    Ok(())
}

pub(super) fn validate_review(review: &Value, sha: &str) -> Result<(), GoalError> {
    if !is_sha256(sha) {
        return Err(fail("review SHA-256 must be lowercase hexadecimal"));
    }
    rejects_claims(review, "review")?;
    if review["schema"] != json!(REVIEW_SCHEMA) || review["qualification_evidence"] != json!(false)
    {
        return Err(fail("review schema or qualification_evidence is invalid"));
    }
    let experiments = array(&review["experiments"], "review experiments")?;
    if experiments.len() != 3 {
        return Err(fail("review must contain exactly three experiments"));
    }
    for (index, experiment) in experiments.iter().enumerate() {
        rejects_claims(experiment, "review experiment")?;
        if experiment["arm"] != json!(ARMS[index]) {
            return Err(fail(format!(
                "review experiments must be exact ordered arms {:?}",
                ARMS
            )));
        }
        let controls = array(&experiment["modeled_controls"], "modeled_controls")?;
        let mut seen = BTreeSet::new();
        for control in controls {
            let value = control
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| fail("modeled_controls must contain non-empty strings"))?;
            if !seen.insert(value.to_string()) {
                return Err(fail("duplicate modeled_control in review"));
            }
        }
    }
    Ok(())
}

fn controls(review: &Value) -> Result<Vec<Vec<String>>, GoalError> {
    let experiments = array(&review["experiments"], "review experiments")?;
    let mut out = Vec::new();
    for experiment in experiments {
        let controls = array(&experiment["modeled_controls"], "modeled_controls")?;
        out.push(
            controls
                .iter()
                .map(|control| text(control, "modeled control").map(str::to_string))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    Ok(out)
}

fn signed_delta(arm: &Obs, base: &Obs, key: &str) -> Result<i64, GoalError> {
    let value = *arm
        .metrics
        .get(key)
        .ok_or_else(|| fail(format!("arm lacks metric {key}")))?;
    let baseline = *base
        .metrics
        .get(key)
        .ok_or_else(|| fail(format!("baseline lacks metric {key}")))?;
    let raw = if value >= baseline {
        i64::try_from(value - baseline)
    } else {
        i64::try_from(baseline - value).map(|n| -n)
    };
    raw.map_err(|_| fail(format!("metric delta overflow for {key}")))
}

fn compare(arm: &Obs, base: &Obs) -> Result<Value, GoalError> {
    let mut delta = BTreeMap::new();
    for key in arm.metrics.keys() {
        delta.insert(key.clone(), json!(signed_delta(arm, base, key)?));
    }
    let mut same = BTreeMap::new();
    for (key, value) in &arm.flags {
        same.insert(
            key.clone(),
            *value
                == *base
                    .flags
                    .get(key)
                    .ok_or_else(|| fail(format!("baseline lacks flag {key}")))?,
        );
    }
    let mut digest_equal = BTreeMap::new();
    for (key, value) in &arm.digests {
        digest_equal.insert(
            key.clone(),
            value
                == base
                    .digests
                    .get(key)
                    .ok_or_else(|| fail(format!("baseline lacks digest {key}")))?,
        );
    }
    Ok(json!({
        "delta": delta,
        "same": same,
        "digest_equal": digest_equal,
    }))
}

pub(super) fn build(
    review: &Value,
    review_sha: &str,
    bin_sha: &str,
    bin_bytes: u64,
    bundle: &EvidenceBundle,
    verify: &Value,
) -> Result<Built, GoalError> {
    validate_review(review, review_sha)?;
    let plan_sha = sha256_hex(super::PLAN);
    let protocol_sha = sha256_hex(super::PROTOCOL);
    if !is_sha256(bin_sha) {
        return Err(fail("invalid runner digest"));
    }
    evidence::validate_verify(verify, bundle)?;
    let modeled = controls(review)?;
    let mut before = Vec::new();
    let mut after = Vec::new();
    for (index, name) in ARMS.iter().copied().enumerate() {
        before.push(observe::before(name, &bundle.arms[index], bundle)?);
        after.push(observe::after(&verify["restored"][index], bundle)?);
    }
    let mut experiments = Vec::new();
    for (index, name) in ARMS.iter().copied().enumerate() {
        let mapping = control_mapping(review, name, &modeled[index])?;
        let against_before = json!({
            "Native": compare(&before[index], &before[0])?,
            "Renewable": compare(&before[index], &before[1])?,
        });
        let against_after = json!({
            "Native": compare(&after[index], &after[0])?,
            "Renewable": compare(&after[index], &after[1])?,
        });
        experiments.push(json!({
            "arm": name,
            "modeled_controls": modeled[index],
            "mapping": mapping,
            "before": before[index].value,
            "after": after[index].value,
            "against": {
                "before": against_before,
                "after": against_after,
            },
            "observations": [
                "Stored D026 arm report observations before independent restore verification.",
                "Fresh qoredb-reference verify recreated the restore, retry and branch index-repair results after verification.",
            ],
            "gaps": mapping::arm_gaps(name, modeled[index].is_empty()),
        }));
    }
    let profile: Value = parse_json(super::PLAN, "built-in domain-plan.json")?;
    let linkage = json!({
        "review_sha256": review_sha,
        "review_schema": review["schema"],
        "review_arms": ARMS,
        "qualification_evidence": false,
        "qualification_claim": "executable_mechanism_projection_only",
        "candidate_qualified": false,
        "report": {
            "schema": review["schema"],
            "arms": ARMS,
            "sha256": review_sha,
        },
        "sources": {
            "plan": {
                "path": "docs/research/domain-plan.json",
                "sha256": plan_sha,
            },
            "protocol": {
                "path": "docs/research/domain-protocol.md",
                "sha256": protocol_sha,
            },
        },
        "evidence_sha256": bundle.evidence_sha,
        "history": bundle.history,
    });
    let runner = json!({
        "binary_sha256": bin_sha,
        "binary_bytes": bin_bytes,
        "trust": "external trusted executable plus external SHA-256 pin; no binary path or bytes come from data",
        "shell": false,
        "built_in": [
            "docs/research/domain-plan.json",
            "docs/research/domain-protocol.md",
        ],
        "timeouts_s": {"plan": 30, "run": 3600, "verify": 3600},
        "invocations": 3,
        "commands": [
            {"kind": "plan", "argv": ["plan"]},
            {
                "kind": "run",
                "argv": ["run", "--generated", "domain"],
            },
            {
                "kind": "verify",
                "argv": ["verify", "domain", bundle.evidence_sha, "restore"],
            },
        ],
    });
    let workload = json!({
        "profile": profile,
        "profile_sha256": plan_sha,
        "protocol_sha256": protocol_sha,
        "arms": ARMS,
        "history": bundle.history,
        "domain": bundle.domain_id,
        "seed": bundle.evidence["seed"],
        "head": bundle.head,
        "inventory": bundle.inventory,
        "checks": bundle.checks,
    });
    let domain = json!({
        "schema": EVIDENCE_SCHEMA,
        "evidence_sha256": bundle.evidence_sha,
        "qualification_evidence": false,
        "plan_sha256": bundle.evidence["plan_sha256"],
        "profile_sha256": bundle.evidence["profile_sha256"],
        "checks": bundle.evidence["checks"],
        "history": bundle.history,
        "head": bundle.head,
        "domain": bundle.domain_id,
        "seed": bundle.evidence["seed"],
        "inventory": bundle.inventory,
        "arms": bundle.arms_summary,
        "files": bundle.files,
        "measured": true,
        "representative": false,
    });
    let deployment = json!({
        "schema": SCHEMA,
        "qualification_evidence": false,
        "linkage": linkage,
        "report": bundle.run_envelope(),
        "runner": runner,
        "workload": workload,
        "domain": domain,
        "restore": verify,
        "experiments": experiments,
        "observations": OBSERVATIONS,
        "gaps": GAPS,
    });
    let bytes = serde_json::to_vec(&deployment)?;
    Ok(Built {
        bytes,
        value: deployment,
    })
}

pub(super) fn envelope(deployment: &Value, digest: &str, command: &str, meter: &Meter) -> Value {
    json!({
        "schema": deployment["schema"],
        "qualification_evidence": false,
        "ok": true,
        "verified": true,
        "command": command,
        "sha256": digest,
        "review_sha256": deployment["linkage"]["review_sha256"],
        "evidence_sha256": deployment["linkage"]["evidence_sha256"],
        "history": deployment["workload"]["history"],
        "checks": deployment["workload"]["checks"],
        "arms": deployment["experiments"],
        "restored": deployment["restore"]["restored"],
        "observations": deployment["observations"],
        "gaps": deployment["gaps"],
        "execution": {
            "commands": meter.commands,
            "total_ms": meter.total_ms,
            "max_ms": meter.max_ms,
        },
    })
}
