//! D071: synthesize a bounded transition and price its complete recovery schedule.
use super::{Result, check, invalid, layout, lifecycle};
use crate::canonical::{digest_of, sha256_hex};
use serde::Serialize;
use serde_json::{Value, json};

mod prices;
mod synthesis;

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/native-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/native-protocol.md");
const PRIOR: &[u8] = include_bytes!("../../../../docs/research/lifecycle-070.json");

fn validate(p: &Value, receipt: &[u8]) -> Result<Value> {
    let note: Value = serde_json::from_slice(PRIOR)?;
    let r: Value = serde_json::from_slice(receipt)?;
    check(
        p["schema"] == "qoredb-goals/native-plan/v1"
            && p["task"] == note["task"]
            && p["protocol_sha256"] == sha256_hex(PROTOCOL)
            && p["lifecycle_receipt_sha256"] == sha256_hex(receipt)
            && p["lifecycle_receipt_sha256"] == note["evidence_sha256"]
            && p["lifecycle_space_sha256"] == r["space_sha256"]
            && p["source_sha256"] == r["report_sha256"]
            && p["inventory_sha256"] == r["physical"]["inventory_sha256"]
            && p["width"] == 8
            && p["windows"] == 3
            && p["contexts"] == 4
            && p["record_bytes"] == 28672
            && p["seal_bytes"] == 2048
            && p["filter_caps"] == json!([0, 1024, 1536, 2048])
            && p["proof_periods"] == json!([1, 3, 8])
            && p["extra_absent"] == 256
            && p["adaptive_bytes"] == 1536
            && p["activation_ns"] == 500
            && p["observation_ns"] == 1000
            && p["qualification_evidence"] == false,
        "changed native plan or physical pins",
    )?;
    check(
        r["schema"] == "qoredb-goals/verify-lifecycle/v2"
            && r["verified"] == true
            && r["plan_sha256"] == sha256_hex(lifecycle::PLAN)
            && r["physical"]["history_frames"] == 4848
            && r["physical"]["votes"] == 288
            && r["summary"]["windows"] == 144
            && r["summary"]["live_fits"] == 0
            && [
                "representative",
                "hardware_verified",
                "deployment_authorized",
                "qualification_evidence",
            ]
            .iter()
            .all(|k| r[*k] == false),
        "not the closed D070 comparator",
    )?;
    Ok(r)
}

pub fn space(
    priced: &[u8],
    routed: &[u8],
    owner: &[u8],
    layout_receipt: &[u8],
    receipt: &[u8],
) -> Result<Value> {
    let p: Value = serde_json::from_slice(PLAN)?;
    let r = validate(&p, receipt)?;
    let original = layout::space(priced, routed, owner)?;
    let control = lifecycle::space(priced, routed, owner, layout_receipt)?;
    check(
        p["prices_sha256"] == sha256_hex(priced)
            && p["upstream_sha256"] == sha256_hex(routed)
            && p["layout_receipt_sha256"] == sha256_hex(layout_receipt)
            && p["owner_receipt_sha256"] == sha256_hex(owner)
            && digest_of(&control)? == p["lifecycle_space_sha256"]
            && control["layout_space_sha256"] == digest_of(&original)?,
        "changed native control inputs",
    )?;
    let synthesis = synthesis::synthesize()?;
    let prices = prices::sweep(&original, &control)?;
    let summary = json!({"programs":synthesis["programs"].as_array().map(Vec::len),
        "safe":synthesis["safe"],"release_worlds":synthesis["release"]["worlds"],
        "guard_mask":synthesis["release"]["mask"],"admitted":prices["admitted"],
        "boundaries":prices["boundaries"],"qualification_evidence":false});
    let result = json!({"schema":"qoredb-goals/native-space/v1","plan_sha256":sha256_hex(PLAN),
        "receipt_sha256":sha256_hex(receipt),"source_sha256":p["source_sha256"],
        "inventory_sha256":p["inventory_sha256"],"controls":control["summary"],
        "observed":r["summary"]["growth"],"synthesis":synthesis,"prices":prices,"summary":summary,
        "hardware_verified":false,"representative":false,"deployment_authorized":false,
        "qualification_evidence":false});
    check(
        serde_json::to_vec(&result)?.len() <= 4 << 20,
        "native space exceeds bound",
    )?;
    Ok(result)
}
