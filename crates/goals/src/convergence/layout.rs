//! D069: price four immutable input layout treatments on D068 serving work.
use super::{Result, check, invalid};
use crate::{
    TaskKey,
    canonical::{digest_of, is_sha256, sha256_hex},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/layout-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/layout-protocol.md");
const ONLINE_NOTE: &[u8] = include_bytes!("../../../../docs/research/online-068.json");
pub const WIDTH: u64 = 8;
pub const CONTEXTS: u64 = 4;
pub const WINDOWS: u64 = 3;
pub const REPETITIONS: u64 = 4;
pub const EXTRA_BYTES: u64 = 262_144;
pub const REQUEST_CAP: u64 = 384;
pub const REPLY_CAP: u64 = 1280;
pub const VIEW_NS: u64 = 1000;
pub const COMPLETE_HEADER: u64 = 512;
pub const SLICE_HEADER: u64 = 71;
pub const BASE_PEAK: u64 = 573_287_379;
pub const GRANT_PEAK: u64 = 595_398_259;
pub const STEP_NS: [u64; 3] = [16_000, 32_000, 646_641];
const RESERVE: u64 = 9_854_976;
const ARMS: [&str; 4] = ["base", "grant", "slices", "both"];
const PATHS: [&str; 2] = ["index", "view"];

mod cells;
mod rows;
mod summary;
#[cfg(test)]
mod tests;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutPlan {
    schema: String,
    task: TaskKey,
    protocol_sha256: String,
    online_space_sha256: String,
    online_receipt_sha256: String,
    prices_sha256: String,
    upstream_sha256: String,
    owner_receipt_sha256: String,
    width: u64,
    contexts: u64,
    windows: u64,
    repetitions: u64,
    extra_bytes: u64,
    request_cap: u64,
    reply_cap: u64,
    view_ns: u64,
    complete_header: u64,
    slice_header: u64,
    qualification_evidence: bool,
}

fn online_receipt_sha() -> Result<String> {
    let note: Value = serde_json::from_slice(ONLINE_NOTE)?;
    let sha = note["evidence_sha256"]
        .as_str()
        .ok_or_else(|| invalid("missing D068 online receipt"))?;
    check(
        note["schema"] == "qoredb-goals/design/v1" && is_sha256(sha),
        "changed D068 online note",
    )?;
    Ok(sha.into())
}

fn validate_plan(
    p: &LayoutPlan,
    prices: &[u8],
    routes: &[u8],
    receipt: &[u8],
    online_space_sha: &str,
    online_note_sha: &str,
) -> Result<()> {
    p.task.validate()?;
    check(
        p.schema == "qoredb-goals/layout-plan/v1"
            && p.protocol_sha256 == sha256_hex(PROTOCOL)
            && p.prices_sha256 == sha256_hex(prices)
            && p.upstream_sha256 == sha256_hex(routes)
            && p.owner_receipt_sha256 == sha256_hex(receipt)
            && p.online_space_sha256 == online_space_sha
            && p.online_receipt_sha256 == online_note_sha
            && p.width == WIDTH
            && p.contexts == CONTEXTS
            && p.windows == WINDOWS
            && p.repetitions == REPETITIONS
            && p.extra_bytes == EXTRA_BYTES
            && p.request_cap == REQUEST_CAP
            && p.reply_cap == REPLY_CAP
            && p.view_ns == VIEW_NS
            && p.complete_header == COMPLETE_HEADER
            && p.slice_header == SLICE_HEADER
            && !p.qualification_evidence,
        "changed layout plan or pins",
    )
}

pub fn space(prices: &[u8], routes: &[u8], receipt: &[u8]) -> Result<Value> {
    let plan: LayoutPlan = serde_json::from_slice(PLAN)?;
    let previous = super::online::space(prices, routes, receipt)?;
    let online_space_sha = digest_of(&previous)?;
    let online_note_sha = online_receipt_sha()?;
    validate_plan(
        &plan,
        prices,
        routes,
        receipt,
        &online_space_sha,
        &online_note_sha,
    )?;
    let rows = rows::build(&previous)?;
    let (base_peak, grant_peak) = rows::peaks(&rows)?;
    let parsed_routes: Value = serde_json::from_slice(routes)?;
    let prior_reserve = previous["additional_reserved_bytes"]
        .as_u64()
        .ok_or_else(|| invalid("missing online reserve"))?;
    let extra = prior_reserve
        .checked_add(EXTRA_BYTES)
        .ok_or_else(|| invalid("layout reserve overflow"))?;
    check(extra == RESERVE, "changed layout reserve")?;
    let cold_base = super::upstream::owner::reprice(&parsed_routes, base_peak, extra)?;
    let cold_grant = super::upstream::owner::reprice(&parsed_routes, grant_peak, extra)?;
    let base_fit = [
        cells::cold_fit(&cold_base, 50)?,
        cells::cold_fit(&cold_base, 100)?,
    ];
    let grant_fit = [
        cells::cold_fit(&cold_grant, 50)?,
        cells::cold_fit(&cold_grant, 100)?,
    ];
    let cold_fits = [
        ("base", base_fit),
        ("grant", grant_fit),
        ("slices", base_fit),
        ("both", grant_fit),
    ];
    let (cell_rows, summary) = cells::sweep(&rows, cold_fits)?;
    let cold = json!({"base_slices": cold_base, "grant_both": cold_grant});
    let out = json!({
        "schema": "qoredb-goals/layout-space/v1",
        "plan_sha256": sha256_hex(PLAN),
        "online_space_sha256": online_space_sha,
        "online_receipt_sha256": online_note_sha,
        "rows": rows,
        "cells": cell_rows,
        "summary": summary,
        "cold": cold,
        "additional_reserved_bytes": extra,
        "step_ns": STEP_NS,
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
        "limits": [
            "Projected deterministic allocation prices, not measured hardware, protection, representative workload or deployment authority.",
            "Layout ledger, JSON envelope and joined-view checks are stipulated byte and elapsed allowances; serialized ledger growth is modeled, not measured.",
            "Cold checks reprice only the D064 foreground frontiers under each peak group's worst ordering rate and the inherited reserve plus 262,144 B; no larger menu or monotonicity follows.",
            "CPU and elapsed checks are independent integer bounds over all fourteen rows; no observation is claimed for a modeled pass."
        ]
    });
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "layout report exceeds 4 MiB",
    )?;
    Ok(out)
}
