//! D073: one checked caller body, separately selected fields and a paid reader.
use super::{Result, causal, check, layout};
use crate::canonical::{digest_of, sha256_hex};
use serde_json::{Value, json};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/address-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/address-protocol.md");
const SOURCES: &[u8] = include_bytes!("../../../../docs/research/address-sources.md");
const PRIOR: &[u8] = include_bytes!("../../../../docs/research/causal-072.json");
pub const TABLE_BYTES: u64 = 32 * 48;
pub const VIEW_BYTES: u64 = 1_024;
pub const POINT_BYTES: u64 = 2_048;
pub const EDIT_BYTES: u64 = 1_024;
pub const PASSES: u64 = 3;

fn validate(inputs: [&[u8]; 7]) -> Result<Value> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    let note: Value = serde_json::from_slice(PRIOR)?;
    let pins = [
        "prices_sha256",
        "upstream_sha256",
        "owner_receipt_sha256",
        "layout_receipt_sha256",
        "lifecycle_receipt_sha256",
        "native_receipt_sha256",
        "causal_receipt_sha256",
    ];
    check(
        plan["schema"] == "qoredb-goals/address-plan/v1"
            && plan["task"] == note["task"]
            && plan["protocol_sha256"] == sha256_hex(PROTOCOL)
            && plan["sources_sha256"] == sha256_hex(SOURCES)
            && plan["causal_receipt_sha256"] == note["evidence_sha256"]
            && pins
                .into_iter()
                .zip(inputs)
                .all(|(k, v)| plan[k] == sha256_hex(v))
            && plan["width"] == 8
            && plan["members"] == 3
            && plan["contexts"] == 4
            && plan["windows"] == 3
            && plan["repetitions"] == 4
            && plan["view_bytes"] == VIEW_BYTES
            && plan["point_bytes"] == POINT_BYTES
            && plan["edit_bytes"] == EDIT_BYTES
            && plan["passes"] == PASSES
            && plan["stride"] == 48
            && plan["edits"] == 32
            && plan["qualification_evidence"] == false,
        "changed address plan or evidence",
    )?;
    let prior: Value = serde_json::from_slice(inputs[6])?;
    check(
        prior["schema"] == "qoredb-goals/verify-causal/v1"
            && prior["verified"] == true
            && prior["plan_sha256"] == sha256_hex(causal::PLAN)
            && prior["space_sha256"] == plan["causal_space_sha256"]
            && prior["native_receipt_sha256"] == plan["native_receipt_sha256"]
            && prior["physical"]["history_stores"] == 3072
            && prior["physical"]["votes"] == 1152
            && prior["summary"]["windows"] == 576
            && [
                "hardware_verified",
                "deployment_authorized",
                "representative",
                "qualification_evidence",
            ]
            .iter()
            .all(|k| prior[*k] == false),
        "unverified causal control",
    )?;
    Ok(plan)
}

pub fn space(inputs: [&[u8]; 7]) -> Result<Value> {
    let plan = validate(inputs)?;
    let [priced, routes, owner, ledger, receipt, native, _] = inputs;
    let prior = causal::space([priced, routes, owner, ledger, receipt, native])?;
    check(
        digest_of(&prior)? == plan["causal_space_sha256"] && prior["summary"]["admitted"] == true,
        "changed or unfunded D072 handoff",
    )?;
    let rows = layout::space(priced, routes, owner)?;
    let mut out = causal::reprice(&rows, priced)?;
    out["schema"] = json!("qoredb-goals/address-space/v1");
    out["plan_sha256"] = json!(sha256_hex(PLAN));
    out["causal_space_sha256"] = plan["causal_space_sha256"].clone();
    out["causal_receipt_sha256"] = plan["causal_receipt_sha256"].clone();
    out["handoff"] = prior["summary"].clone();
    out["limits_of_evidence"] = json!([
        "The single-record path is a conditional service price, not a measured vote or deployment.",
        "Only the bounded read tier is eligible. A wide input can exceed the native record envelope.",
        "The live ledger, projection and proof drain are additional to the proposed fused representation."
    ]);
    for k in [
        "hardware_verified",
        "representative",
        "deployment_authorized",
        "qualification_evidence",
    ] {
        out[k] = Value::Bool(false);
    }
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "address output too large",
    )?;
    Ok(out)
}
