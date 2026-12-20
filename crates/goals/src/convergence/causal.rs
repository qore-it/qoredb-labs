//! D072: price the work of getting the next responding pair to the same prefix.
use super::{Result, check, invalid, layout, native, upstream};
use crate::canonical::{digest_of, sha256_hex};
use serde_json::{Value, json};

mod handoff;
mod prices;
pub(super) use prices::address::reprice;
pub use prices::portfolio;

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/causal-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/causal-protocol.md");
const PRIOR: &[u8] = include_bytes!("../../../../docs/research/native-071.json");

fn validate(inputs: [&[u8]; 6]) -> Result<Value> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    let note: Value = serde_json::from_slice(PRIOR)?;
    let fields = [
        "prices_sha256",
        "upstream_sha256",
        "owner_receipt_sha256",
        "layout_receipt_sha256",
        "lifecycle_receipt_sha256",
        "native_receipt_sha256",
    ];
    check(
        plan["schema"] == "qoredb-goals/causal-plan/v1"
            && plan["task"] == note["task"]
            && plan["protocol_sha256"] == sha256_hex(PROTOCOL)
            && plan["native_receipt_sha256"] == note["evidence_sha256"]
            && fields
                .into_iter()
                .zip(inputs)
                .all(|(k, v)| plan[k] == sha256_hex(v))
            && plan["width"] == 8
            && plan["windows"] == 3
            && plan["repetitions"] == 8
            && plan["members"] == 3
            && plan["contexts"] == 4
            && plan["transfer_bytes"] == 31232
            && plan["transfer_passes"] == 61440
            && plan["order_bps"] == 1083273391
            && plan["seal_period"] == 3
            && plan["qualification_evidence"] == false,
        "changed causal plan or evidence",
    )?;
    let prior: Value = serde_json::from_slice(inputs[5])?;
    check(
        prior["schema"] == "qoredb-goals/verify-native/v1"
            && prior["verified"] == true
            && prior["plan_sha256"] == sha256_hex(native::PLAN)
            && prior["space_sha256"] == plan["native_space_sha256"]
            && prior["receipt_sha256"] == plan["lifecycle_receipt_sha256"]
            && prior["summary"]["ranked_probes"] == 55040
            && prior["summary"]["files"] == 20
            && [
                "hardware_verified",
                "representative",
                "deployment_authorized",
                "qualification_evidence",
            ]
            .iter()
            .all(|k| prior[*k] == false),
        "unverified native control",
    )?;
    Ok(plan)
}

pub fn space(inputs: [&[u8]; 6]) -> Result<Value> {
    let plan = validate(inputs)?;
    let [priced, routed, owner, ledger, receipt, _] = inputs;
    let prior = native::space(priced, routed, owner, ledger, receipt)?;
    check(
        digest_of(&prior)? == plan["native_space_sha256"],
        "native schedule changed",
    )?;
    let history = layout::space(priced, routed, owner)?;
    let graph = handoff::solve()?;
    let quote = prices::sweep(&history, priced)?;
    let summary = json!({"admitted":graph["admitted"]==true && quote["admitted"]==true,
        "schedules":graph["schedules"],"forced":graph["forced"],"boundaries":quote["boundaries"]});
    let out = json!({"schema":"qoredb-goals/causal-space/v1","plan_sha256":sha256_hex(PLAN),
        "native_space_sha256":plan["native_space_sha256"],"native_receipt_sha256":plan["native_receipt_sha256"],
        "handoff":graph,"prices":quote,"summary":summary,"representative":false,"hardware_verified":false,
        "deployment_authorized":false,"qualification_evidence":false});
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "causal-space output too large",
    )?;
    Ok(out)
}
