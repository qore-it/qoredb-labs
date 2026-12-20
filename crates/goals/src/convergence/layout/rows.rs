//! Expand D068 rows into the four D069 input-layout treatments.
use super::super::{Result, check, invalid};
use super::{ARMS, BASE_PEAK, COMPLETE_HEADER, GRANT_PEAK, SLICE_HEADER, VIEW_NS};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const STAGE_FACTOR: u64 = 6;
const ADDED_BYTES: u64 = 1760;
const VOTERS: u64 = 2;
const HEADERS: u64 = 8;
const CODEC_EARLY: u64 = 3;
const OLD_WIRE_GROUPS: [u64; 2] = [128, 160];
const NEW_WIRE_GROUPS: [u64; 2] = [768, 1280];
const LATER_REPLY_GRANTS: u64 = 9;
const PENDING_REPLY_GRANTS: u64 = 2;
const DEFAULT_GRANTS: u64 = 1;

#[derive(Clone, Deserialize)]
pub(super) struct SourceRow {
    pub arm: String,
    pub g: u64,
    pub pending: bool,
    pub late: bool,
    pub label: String,
    pub budget: u64,
    pub count: u64,
    pub checks: u64,
    pub writes: u64,
    pub turns: u64,
    pub caller: u64,
    pub local: u64,
    pub bytes: u64,
    pub wire_ns: u64,
    pub work: u64,
    pub new_bytes: u64,
    pub stage: u64,
    pub path: String,
}

#[derive(Clone, Serialize)]
pub(super) struct Row {
    pub arm: &'static str,
    pub g: u64,
    pub pending: bool,
    pub path: &'static str,
    pub late: bool,
    pub label: String,
    pub budget: u64,
    pub count: u64,
    pub checks: u64,
    pub turns: u64,
    pub caller: u64,
    pub local: u64,
    pub grants: u64,
    pub auth_ns: u64,
    pub bytes: u64,
    pub wire_ns: u64,
    pub order_bps: u64,
    pub work: u64,
    pub online: u64,
    pub ledger: u64,
    pub codec: u64,
    pub extra: u64,
}

fn to_u64(value: u128, message: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| invalid(message))
}

fn path(value: &str) -> Result<&'static str> {
    match value {
        "index" => Ok("index"),
        "view" => Ok("view"),
        _ => Err(invalid("unknown layout path")),
    }
}

pub(super) fn grant_count(arm: &str, label: &str, pending: bool) -> Result<u64> {
    if !ARMS.contains(&arm) {
        return Err(invalid("unknown layout arm"));
    }
    if !matches!(arm, "grant" | "both") {
        return Ok(0);
    }
    if matches!(label, "Reply:1" | "Reply:2") {
        Ok(if pending {
            PENDING_REPLY_GRANTS
        } else {
            LATER_REPLY_GRANTS
        })
    } else {
        Ok(DEFAULT_GRANTS)
    }
}

fn wire(n: u64, gbps: u64) -> u128 {
    (u128::from(n) * 8).div_ceil(u128::from(gbps))
}

pub(super) fn wire_delta(gbps: u64, grants: u64) -> Result<u64> {
    check(matches!(gbps, 50 | 100), "unknown layout link rate")?;
    let new = wire(NEW_WIRE_GROUPS[0], gbps) + wire(NEW_WIRE_GROUPS[1], gbps);
    let old = wire(OLD_WIRE_GROUPS[0], gbps) + wire(OLD_WIRE_GROUPS[1], gbps);
    check(new >= old, "shrinking layout wire")?;
    to_u64(
        u128::from(grants) * (new - old),
        "layout wire delta overflow",
    )
}

pub(super) fn order_bps(bytes: u64, count: u64, budget: u64) -> Result<u64> {
    check(budget > 0, "zero layout budget")?;
    let rate =
        (u128::from(bytes) * u128::from(count) * 800_000_000u128).div_ceil(u128::from(budget));
    to_u64(rate, "layout order rate overflow")
}

pub(super) fn expand(old: &SourceRow, arm: &'static str) -> Result<Row> {
    check(old.arm == "push", "missing D068 push row")?;
    check(matches!(old.g, 50 | 100), "unknown layout link rate")?;
    check(old.count > 0 && old.budget > 0, "invalid D068 layout row")?;
    check(
        old.turns >= old.checks && old.turns - old.checks == old.writes,
        "changed D068 write count",
    )?;
    check(
        old.stage.is_multiple_of(STAGE_FACTOR),
        "layout stage not divisible",
    )?;
    let path = path(&old.path)?;
    let h = u128::from(old.stage / STAGE_FACTOR);
    let header = if matches!(arm, "base" | "grant") {
        COMPLETE_HEADER
    } else {
        SLICE_HEADER
    };
    let grants = grant_count(arm, &old.label, old.pending)?;
    let ledger = u128::from(VOTERS) * (h + u128::from(HEADERS) * u128::from(header));
    let codec = if matches!(arm, "slices" | "both") {
        u128::from(CODEC_EARLY + u64::from(old.late)) * h
    } else {
        0
    };
    let extra = ledger + codec;
    let auth = u128::from(grants) * (1 + u128::from(old.late)) * u128::from(VIEW_NS);
    let bytes = u128::from(old.bytes) + u128::from(grants) * u128::from(ADDED_BYTES);
    let bytes = to_u64(bytes, "layout byte overflow")?;
    let wire_ns = to_u64(
        u128::from(old.wire_ns) + u128::from(wire_delta(old.g, grants)?),
        "layout wire overflow",
    )?;
    Ok(Row {
        arm,
        g: old.g,
        pending: old.pending,
        path,
        late: old.late,
        label: old.label.clone(),
        budget: old.budget,
        count: old.count,
        checks: old.checks,
        turns: old.turns,
        caller: old.caller,
        local: old.local,
        grants,
        auth_ns: to_u64(auth, "layout auth overflow")?,
        bytes,
        wire_ns,
        order_bps: order_bps(bytes, old.count, old.budget)?,
        work: old.work,
        online: old.new_bytes,
        ledger: to_u64(ledger, "layout ledger overflow")?,
        codec: to_u64(codec, "layout codec overflow")?,
        extra: to_u64(extra, "layout extra overflow")?,
    })
}

pub(super) fn build(previous: &Value) -> Result<Vec<Row>> {
    let raw = previous["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing D068 rows"))?;
    check(raw.len() == 224, "changed D068 row count")?;
    let mut sources = Vec::with_capacity(raw.len());
    for item in raw {
        sources.push(serde_json::from_value(item.clone())?);
    }
    let mut rows = Vec::with_capacity(896);
    for old in &sources {
        for arm in ARMS {
            rows.push(expand(old, arm)?);
        }
    }
    check(rows.len() == 896, "lost layout row")?;
    Ok(rows)
}

pub(super) fn peaks(rows: &[Row]) -> Result<(u64, u64)> {
    let base = rows
        .iter()
        .filter(|r| matches!(r.arm, "base" | "slices"))
        .map(|r| r.order_bps)
        .max()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("missing layout base peak"))?;
    let grant = rows
        .iter()
        .filter(|r| matches!(r.arm, "grant" | "both"))
        .map(|r| r.order_bps)
        .max()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("missing layout grant peak"))?;
    check(base == BASE_PEAK, "changed layout base peak")?;
    check(grant == GRANT_PEAK, "changed layout grant peak")?;
    Ok((base, grant))
}
