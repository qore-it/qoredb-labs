//! D067: price direct push against voter fetch on the checked D066 owner price.
use super::{Result, check, owner, upstream};
use crate::canonical::{digest_of, sha256_hex};
use serde_json::{Value, json};

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/delivery-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/delivery-protocol.md");
pub const CHECK_BYTES: u64 = 64;
pub const REPLY_BYTES: u64 = 160;
pub const NOTICE_BYTES: u64 = 104;
pub const TAG_BYTES: u64 = 16;
pub const BODY_LIMIT: u64 = 65536;
pub const CONTEXTS: u64 = 4;
pub const REPETITIONS: u64 = 4;
pub const STEP_NS: [u64; 3] = [16_000, 32_000, 646_641];

mod cells;
pub(super) use cells::cold_fit;
mod rows;
#[cfg(test)]
mod tests;

use rows::Row;

fn validate_plan(
    plan: &Value,
    prices: &[u8],
    routes: &[u8],
    owner_space: &str,
    receipt_sha: &str,
) -> Result<()> {
    check(
        plan["schema"] == "qoredb-goals/delivery-plan/v1"
            && plan["protocol_sha256"] == sha256_hex(PROTOCOL)
            && plan["prices_sha256"] == sha256_hex(prices)
            && plan["upstream_sha256"] == sha256_hex(routes)
            && plan["owner_space_sha256"] == owner_space
            && plan["owner_receipt_sha256"] == receipt_sha
            && plan["check_bytes"] == CHECK_BYTES
            && plan["reply_bytes"] == REPLY_BYTES
            && plan["notice_bytes"] == NOTICE_BYTES
            && plan["tag_bytes"] == TAG_BYTES
            && plan["body_limit"] == BODY_LIMIT
            && plan["contexts"] == CONTEXTS
            && plan["repetitions"] == REPETITIONS
            && plan["qualification_evidence"] == false,
        "changed delivery plan or pins",
    )
}

fn validate_receipt(raw: &[u8], owner_space: &str) -> Result<Value> {
    let receipt: Value = serde_json::from_slice(raw)?;
    check(
        serde_json::to_vec(&receipt)? == raw
            && receipt["schema"] == "qoredb-goals/verify-owner/v1"
            && receipt["verified"] == true
            && receipt["plan_sha256"] == sha256_hex(crate::order::owner::PLAN)
            && receipt["space_sha256"] == owner_space
            && receipt["qualification_evidence"] == false
            && receipt["representative"] == false
            && receipt["hardware_verified"] == false
            && receipt["deployment_authorized"] == false,
        "invalid D066 owner receipt",
    )?;
    Ok(receipt)
}

fn report_cold(parsed_routes: &Value, rows: &[Row]) -> Result<(u64, Value, Value)> {
    let push = rows::peak(rows, "push")?;
    let fetch = rows::peak(rows, "fetch")?;
    let extra = owner::MEMORY
        .checked_add(
            4u64.checked_mul(BODY_LIMIT)
                .ok_or_else(|| super::invalid("delivery reserve overflow"))?,
        )
        .ok_or_else(|| super::invalid("delivery reserve overflow"))?;
    let pushed = upstream::owner::reprice(parsed_routes, push, extra)?;
    let fetched = upstream::owner::reprice(parsed_routes, fetch, extra)?;
    Ok((extra, pushed, fetched))
}

pub fn space(prices: &[u8], routes: &[u8], receipt: &[u8]) -> Result<Value> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    let previous = owner::space(prices, routes)?;
    let owner_space = digest_of(&previous.report)?;
    let receipt_sha = sha256_hex(receipt);
    validate_plan(&plan, prices, routes, &owner_space, &receipt_sha)?;
    validate_receipt(receipt, &owner_space)?;
    let src: Value = serde_json::from_slice(prices)?;
    let parsed_routes: Value = serde_json::from_slice(routes)?;
    let rows = rows::build(&previous, &src)?;
    let (extra, cold_push, cold_fetch) = report_cold(&parsed_routes, &rows)?;
    let cold_push_fit = [
        cells::cold_fit(&cold_push, 50)?,
        cells::cold_fit(&cold_push, 100)?,
    ];
    let cold_fetch_fit = [
        cells::cold_fit(&cold_fetch, 50)?,
        cells::cold_fit(&cold_fetch, 100)?,
    ];
    let cold = json!({"push": cold_push, "fetch": cold_fetch});
    let (cells, summary) =
        cells::sweep(&rows, [("push", cold_push_fit), ("fetch", cold_fetch_fit)])?;
    let out = json!({
        "schema": "qoredb-goals/delivery-space/v1",
        "plan_sha256": sha256_hex(PLAN),
        "owner_space_sha256": owner_space,
        "owner_receipt_sha256": receipt_sha,
        "rows": rows,
        "cells": cells,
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
            "Cold checks reprice only the D064 foreground frontiers under each arm's worst order and extra reserved memory; no larger menu or monotonicity follows.",
            "CPU and elapsed checks are independent integer bounds over all fourteen rows; no observation is claimed for a modeled pass."
        ]
    });
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "delivery report exceeds 4 MiB",
    )?;
    Ok(out)
}
