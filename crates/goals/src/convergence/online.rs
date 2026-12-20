//! D068: price online indexed serving against a materialized view on D067 push.
use super::{Result, check, delivery, upstream};
use crate::canonical::{digest_of, is_sha256, sha256_hex};
use serde_json::{Value, json};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/online-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/online-protocol.md");
const DELIVERY_NOTE: &[u8] = include_bytes!("../../../../docs/research/delivery-067.json");
pub const CONTEXTS: u64 = 4;
pub const WIDTH: u64 = 8;
pub const PAGE: u64 = 4096;
pub const WINDOWS: u64 = 3;
pub const REPETITIONS: u64 = 6;
pub const EXTRA_BYTES: u64 = 524_288;
pub const PUSH_PEAK: u64 = 573_287_379;
pub const STEP_NS: [u64; 3] = [16_000, 32_000, 646_641];

mod cells;
mod rows;
#[cfg(test)]
mod tests;

fn delivery_receipt_sha() -> Result<String> {
    let note: Value = serde_json::from_slice(DELIVERY_NOTE)?;
    let sha = note["evidence_sha256"]
        .as_str()
        .ok_or_else(|| super::invalid("missing D067 delivery receipt"))?;
    check(
        note["schema"] == "qoredb-goals/design/v1" && is_sha256(sha),
        "changed D067 delivery note",
    )?;
    Ok(sha.into())
}

fn validate_plan(
    plan: &Value,
    prices: &[u8],
    routes: &[u8],
    receipt: &[u8],
    delivery_space_sha: &str,
    delivery_receipt_sha: &str,
) -> Result<()> {
    check(
        plan["schema"] == "qoredb-goals/online-plan/v1"
            && plan["protocol_sha256"] == sha256_hex(PROTOCOL)
            && plan["prices_sha256"] == sha256_hex(prices)
            && plan["upstream_sha256"] == sha256_hex(routes)
            && plan["owner_receipt_sha256"] == sha256_hex(receipt)
            && plan["delivery_space_sha256"] == delivery_space_sha
            && plan["delivery_receipt_sha256"] == delivery_receipt_sha
            && plan["contexts"] == CONTEXTS
            && plan["width"] == WIDTH
            && plan["page"] == PAGE
            && plan["windows"] == WINDOWS
            && plan["repetitions"] == REPETITIONS
            && plan["extra_bytes"] == EXTRA_BYTES
            && plan["qualification_evidence"] == false,
        "changed online plan or pins",
    )
}

pub fn space(prices: &[u8], routes: &[u8], receipt: &[u8]) -> Result<Value> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    let previous = delivery::space(prices, routes, receipt)?;
    let delivery_space_sha = digest_of(&previous)?;
    let delivery_receipt_sha = delivery_receipt_sha()?;
    validate_plan(
        &plan,
        prices,
        routes,
        receipt,
        &delivery_space_sha,
        &delivery_receipt_sha,
    )?;
    let src: Value = serde_json::from_slice(prices)?;
    let parsed_routes: Value = serde_json::from_slice(routes)?;
    let rows = rows::build(&previous, &src)?;
    let peak = rows::push_peak(&rows)?;
    let delivery_extra = previous["additional_reserved_bytes"]
        .as_u64()
        .ok_or_else(|| super::invalid("missing delivery reserve"))?;
    let extra = delivery_extra
        .checked_add(EXTRA_BYTES)
        .ok_or_else(|| super::invalid("online reserve overflow"))?;
    let cold = upstream::owner::reprice(&parsed_routes, peak, extra)?;
    let funded = [cells::cold_fit(&cold, 50)?, cells::cold_fit(&cold, 100)?];
    let (cell_rows, summary) = cells::sweep(&rows, [("index", funded), ("view", funded)])?;
    let out = json!({
        "schema": "qoredb-goals/online-space/v1",
        "plan_sha256": sha256_hex(PLAN),
        "delivery_space_sha256": delivery_space_sha,
        "delivery_receipt_sha256": delivery_receipt_sha,
        "rows": rows,
        "cells": cell_rows,
        "cold": cold,
        "summary": summary,
        "additional_reserved_bytes": extra,
        "step_ns": STEP_NS,
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
        "limits": [
            "Projected deterministic allocation prices, not measured hardware, protection, representative workload or deployment authority.",
            "The same D067 cold controls and additional 524,288 B reserve are charged to both paths.",
            "CPU and elapsed checks are independent integer bounds over all fourteen rows; no observation is claimed for a modeled pass."
        ]
    });
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "online report exceeds 4 MiB",
    )?;
    Ok(out)
}
