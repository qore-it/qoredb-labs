//! D075 primitive inventory for reconstructing D074 without an intact baseline.
use super::super::input;
use super::super::{
    BYTES_NS, CHECK_NS, FLIGHT_NS, LAYOUT_SPACE_SHA256, PRICES_SHA256, WRITE_NS, check, invalid,
};
use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

use crate::convergence::delivery::{BODY_LIMIT, CHECK_BYTES, NOTICE_BYTES, REPLY_BYTES, TAG_BYTES};

const PAGE: u64 = 4_096;
const DECISION_NS: u64 = 2_000;
const APPLICATION_NS: u64 = 5_000;
const POSITION_NS: u64 = 200;
const READ_NS: u64 = 1_000;
const BASE_POSITIONS: u64 = 8;
const PENDING_REPLY_SAVED_CHECKS: u64 = 6;
const DEPENDENT_CALLER_NS: u64 = 16_000;
const COMMITTED_BYTES: u64 = 1_888;
const STEADY_BUDGET_NS: u64 = 800_000_000;
const MAX_EXTRA_WIRE: u64 = 65_536;

type RowKey = (String, u64, bool, bool);
type LayoutBytes = BTreeMap<RowKey, u64>;

#[derive(Serialize, Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub label: String,
    pub g: u64,
    pub pending: bool,
    pub late: bool,
    pub budget: u64,
    pub count: u64,
    pub checks: u64,
    pub caller: u64,
    pub wire_ns: u64,
    pub h: u64,
    pub probes: u64,
    pub reads: u64,
    pub wire_bytes: u64,
}

struct Window {
    shape: String,
    ordinal: u64,
    record_bytes: u64,
    useful_bytes: u64,
    committed: u64,
    probes: u64,
    steps: Vec<Step>,
}

struct Step {
    kind: String,
    request: u64,
    response: u64,
}

fn u64_at(value: &Value, key: &str, message: &str) -> Result<u64, GoalError> {
    value[key].as_u64().ok_or_else(|| invalid(message))
}

fn parse_windows(priced: &[u8]) -> Result<Vec<Window>, GoalError> {
    let value: Value = serde_json::from_slice(priced)?;
    let raw = value["source"]["windows"]
        .as_array()
        .ok_or_else(|| invalid("missing D063 capture windows"))?;
    check(raw.len() == 10, "changed D063 capture row count")?;
    let mut seen = BTreeSet::new();
    let mut windows = Vec::with_capacity(raw.len());
    for item in raw {
        let shape = item["shape"]
            .as_str()
            .ok_or_else(|| invalid("missing captured shape"))?
            .to_string();
        let ordinal = u64_at(item, "ordinal", "missing captured ordinal")?;
        let steps = item["steps"]
            .as_array()
            .ok_or_else(|| invalid("missing captured steps"))?
            .iter()
            .map(|step| {
                Ok(Step {
                    kind: step["kind"]
                        .as_str()
                        .ok_or_else(|| invalid("missing captured step kind"))?
                        .to_string(),
                    request: u64_at(step, "request", "missing captured request")?,
                    response: u64_at(step, "response", "missing captured response")?,
                })
            })
            .collect::<Result<Vec<_>, GoalError>>()?;
        check(steps.len() >= 3, "missing captured write steps")?;
        check(
            seen.insert((shape.clone(), ordinal)),
            "duplicate captured window",
        )?;
        windows.push(Window {
            shape,
            ordinal,
            record_bytes: u64_at(item, "record_bytes", "missing captured record size")?,
            useful_bytes: u64_at(item, "useful_bytes", "missing captured useful bytes")?,
            committed: u64_at(item, "committed", "missing captured committed count")?,
            probes: u64_at(item, "probes", "missing captured probe count")?,
            steps,
        });
    }
    Ok(windows)
}

fn source_window<'a>(
    windows: &'a [Window],
    count: u64,
    label: &str,
) -> Result<&'a Window, GoalError> {
    if count > 1 {
        check(label.starts_with("steady:"), "changed sustained label")?;
        let mut found = windows
            .iter()
            .filter(|w| w.shape == "Guarded" && w.ordinal == 2);
        let window = found
            .next()
            .ok_or_else(|| invalid("missing Guarded:2 window"))?;
        check(found.next().is_none(), "duplicate Guarded:2 window")?;
        return Ok(window);
    }
    check(count == 1, "changed source row count")?;
    let mut found = windows
        .iter()
        .filter(|w| format!("{}:{}", w.shape, w.ordinal) == label);
    let window = found
        .next()
        .ok_or_else(|| invalid("unmatched captured window label"))?;
    check(found.next().is_none(), "duplicate captured window label")?;
    Ok(window)
}

fn is_write(kind: &str) -> bool {
    matches!(kind, "Offer" | "Publish" | "LearnRun")
}

fn write_step<'a>(window: &'a Window, kind: &str) -> Result<&'a Step, GoalError> {
    let mut found = window.steps.iter().filter(|step| step.kind == kind);
    let step = found
        .next()
        .ok_or_else(|| invalid("missing captured write step"))?;
    check(found.next().is_none(), "duplicate captured write step")?;
    Ok(step)
}

fn add_group(bytes: &mut u128, ns: &mut u128, group: u64, gbps: u64) -> Result<(), GoalError> {
    *bytes = bytes
        .checked_add(u128::from(group))
        .ok_or_else(|| invalid("delivery byte overflow"))?;
    let bits = u128::from(group)
        .checked_mul(8)
        .ok_or_else(|| invalid("delivery wire overflow"))?;
    let group_ns = bits.div_ceil(u128::from(gbps));
    *ns = ns
        .checked_add(group_ns)
        .ok_or_else(|| invalid("delivery wire overflow"))?;
    Ok(())
}

fn wire_charge(window: &Window, gbps: u64) -> Result<(u64, u64), GoalError> {
    check(matches!(gbps, 50 | 100), "unknown link rate")?;
    let offer = write_step(window, "Offer")?;
    let publish = write_step(window, "Publish")?;
    let learn = write_step(window, "LearnRun")?;
    check(
        window.record_bytes >= offer.request,
        "captured body below offer",
    )?;
    check(
        window.record_bytes >= PAGE && window.record_bytes <= BODY_LIMIT,
        "captured body size outside bound",
    )?;
    let mut bytes = 0u128;
    let mut ns = 0u128;
    for step in &window.steps {
        if is_write(&step.kind) {
            continue;
        }
        add_group(&mut bytes, &mut ns, 2 * CHECK_BYTES, gbps)?;
        add_group(&mut bytes, &mut ns, REPLY_BYTES, gbps)?;
    }
    let body = 2u64
        .checked_mul(
            NOTICE_BYTES
                .checked_add(window.record_bytes)
                .ok_or_else(|| invalid("push body overflow"))?,
        )
        .ok_or_else(|| invalid("push body overflow"))?;
    add_group(&mut bytes, &mut ns, body, gbps)?;
    add_group(
        &mut bytes,
        &mut ns,
        offer
            .response
            .checked_add(TAG_BYTES)
            .ok_or_else(|| invalid("offer reply overflow"))?,
        gbps,
    )?;
    for step in [publish, learn] {
        for size in [step.request, step.response] {
            add_group(
                &mut bytes,
                &mut ns,
                size.checked_add(TAG_BYTES)
                    .ok_or_else(|| invalid("written reply overflow"))?,
                gbps,
            )?;
        }
    }
    Ok((
        u64::try_from(bytes).map_err(|_| invalid("delivery bytes overflow"))?,
        u64::try_from(ns).map_err(|_| invalid("delivery wire time overflow"))?,
    ))
}

fn base_index_bytes(layout: &Value) -> Result<LayoutBytes, GoalError> {
    let raw = layout["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing D069 rows"))?;
    let mut bytes = BTreeMap::new();
    for row in raw {
        if row["arm"] != "base" || row["path"] != "index" {
            continue;
        }
        let key = (
            row["label"]
                .as_str()
                .ok_or_else(|| invalid("missing D069 row label"))?
                .to_string(),
            row["g"]
                .as_u64()
                .ok_or_else(|| invalid("missing D069 row link"))?,
            row["pending"]
                .as_bool()
                .ok_or_else(|| invalid("missing D069 pending flag"))?,
            row["late"]
                .as_bool()
                .ok_or_else(|| invalid("missing D069 late flag"))?,
        );
        let value = row["bytes"]
            .as_u64()
            .ok_or_else(|| invalid("missing D069 layout bytes"))?;
        check(
            bytes.insert(key, value).is_none(),
            "duplicate D069 Base/Index row",
        )?;
    }
    check(bytes.len() == 112, "changed D069 Base/Index row count")?;
    Ok(bytes)
}

pub fn rows(layout: &Value, priced: &[u8]) -> Result<Vec<Row>, GoalError> {
    check(
        digest_of(layout)? == LAYOUT_SPACE_SHA256,
        "changed D069 layout space",
    )?;
    check(sha256_hex(priced) == PRICES_SHA256, "changed D063 prices")?;
    let data = input::parse_layout(layout)?;
    let windows = parse_windows(priced)?;
    let layout_bytes = base_index_bytes(layout)?;
    let mut out = Vec::with_capacity(112);
    for case in data.cases.values() {
        for source in case.early.iter().chain(case.late.iter()) {
            let window = source_window(&windows, source.count, &source.label)?;
            let later_reply = window.shape == "Reply" && window.ordinal > 0;
            let h = window
                .record_bytes
                .checked_sub(PAGE)
                .ok_or_else(|| invalid("captured record below page"))?;
            check(
                source.h == h,
                "D069 padded H disagrees with captured record",
            )?;
            let probes = window.probes;
            let reads: u64 = if later_reply { 11 } else { 2 };
            let original_checks = u64::try_from(
                window
                    .steps
                    .iter()
                    .filter(|step| !is_write(&step.kind))
                    .count(),
            )
            .map_err(|_| invalid("captured check count overflow"))?;
            let expected_checks =
                if source.pending && matches!(source.label.as_str(), "Reply:1" | "Reply:2") {
                    original_checks
                        .checked_sub(PENDING_REPLY_SAVED_CHECKS)
                        .ok_or_else(|| invalid("pending reply check underflow"))?
                } else {
                    original_checks
                };
            check(source.checks == expected_checks, "changed inspection count")?;
            check(
                source.turns
                    == source
                        .checks
                        .checked_add(3)
                        .ok_or_else(|| invalid("turn overflow"))?,
                "changed turn count",
            )?;
            let expected_caller = if later_reply { DEPENDENT_CALLER_NS } else { 0 };
            check(source.caller == expected_caller, "changed caller charge")?;
            let expected_budget = if source.count > 1 {
                STEADY_BUDGET_NS
            } else {
                window
                    .committed
                    .checked_mul(COMMITTED_BYTES)
                    .and_then(|n| n.checked_mul(8))
                    .ok_or_else(|| invalid("budget overflow"))?
            };
            check(source.budget == expected_budget, "changed row budget")?;
            let record = h
                .checked_add(PAGE)
                .ok_or_else(|| invalid("record overflow"))?;
            let work_factor = 8 + 2 * u64::from(source.late) + 1;
            let expected_work = work_factor
                .checked_mul(record)
                .ok_or_else(|| invalid("work overflow"))?;
            check(source.work == expected_work, "changed work charge")?;
            let local_inner = DECISION_NS
                .checked_add(APPLICATION_NS)
                .and_then(|n| {
                    (BASE_POSITIONS + probes)
                        .checked_mul(POSITION_NS)
                        .and_then(|p| n.checked_add(p))
                })
                .and_then(|n| reads.checked_mul(READ_NS).and_then(|r| n.checked_add(r)))
                .ok_or_else(|| invalid("local charge overflow"))?;
            let expected_local = source
                .count
                .checked_mul(local_inner)
                .ok_or_else(|| invalid("local charge overflow"))?;
            check(source.local == expected_local, "changed local charge")?;
            let stage = 6u64
                .checked_mul(h)
                .ok_or_else(|| invalid("online stage overflow"))?;
            let bind = 4u64
                .checked_mul(PAGE)
                .ok_or_else(|| invalid("online bind overflow"))?;
            let retry = 2u64
                .checked_mul(h)
                .ok_or_else(|| invalid("online retry overflow"))?;
            let returned = window
                .useful_bytes
                .checked_add(if later_reply { 472 } else { 0 })
                .ok_or_else(|| invalid("online return overflow"))?;
            let extra = 2u64
                .checked_mul(h)
                .and_then(|n| {
                    if later_reply {
                        n.checked_add(2 * 20_480)
                    } else {
                        Some(n)
                    }
                })
                .ok_or_else(|| invalid("online index overflow"))?;
            let expected_online = stage
                .checked_add(bind)
                .and_then(|n| n.checked_add(retry))
                .and_then(|n| n.checked_add(returned))
                .and_then(|n| n.checked_add(extra))
                .ok_or_else(|| invalid("online charge overflow"))?;
            check(source.online == expected_online, "changed online charge")?;
            let (wire_bytes, wire_ns) = wire_charge(window, source.g)?;
            check(source.wire_ns == wire_ns, "changed D067 wire time")?;
            let key = (source.label.clone(), source.g, source.pending, source.late);
            check(
                layout_bytes.get(&key) == Some(&wire_bytes),
                "changed D067 wire bytes",
            )?;
            out.push(Row {
                label: source.label.clone(),
                g: source.g,
                pending: source.pending,
                late: source.late,
                budget: source.budget,
                count: source.count,
                checks: source.checks,
                caller: source.caller,
                wire_ns: source.wire_ns,
                h,
                probes,
                reads,
                wire_bytes,
            });
        }
    }
    check(out.len() == 112, "changed D069 Base/Index row count")?;
    Ok(out)
}

pub fn calendars(priced: &[u8], extra_wire: u64) -> Result<Value, GoalError> {
    check(sha256_hex(priced) == PRICES_SHA256, "changed D063 prices")?;
    check(extra_wire <= MAX_EXTRA_WIRE, "extra wire exceeds 65536")?;
    Ok(super::cold_at(priced, extra_wire)?.compact)
}

pub fn grid() -> Vec<[u64; 4]> {
    let mut points = Vec::with_capacity(144);
    for check_ns in CHECK_NS {
        for write_ns in WRITE_NS {
            for bytes_ns in BYTES_NS {
                for flight_ns in FLIGHT_NS {
                    points.push([check_ns, write_ns, bytes_ns, flight_ns]);
                }
            }
        }
    }
    points.sort_unstable();
    points
}
