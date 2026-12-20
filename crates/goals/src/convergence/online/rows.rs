//! Expand the D067 push schedule into D068 online index and view work.
use super::super::{Result, check, invalid};
use super::{PAGE, PUSH_PEAK};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LATER_REPLY_BYTES: u64 = 472;
const LATER_INDEX_WINDOW_BYTES: u64 = 20_480;
const STAGE_FACTOR: u64 = 6;
const BIND_FACTOR: u64 = 4;
const RETRY_FACTOR: u64 = 2;

#[derive(Clone, Deserialize)]
struct DeliveryRow {
    g: u64,
    pending: bool,
    arm: String,
    late: bool,
    label: String,
    count: u64,
    checks: u64,
    writes: u64,
    bytes: u64,
    order_bps: u64,
    wire_ns: u64,
    turns: u64,
    work: u64,
    budget: u64,
    caller: u64,
    local: u64,
}

#[derive(Clone, Serialize)]
pub(super) struct Row {
    pub g: u64,
    pub pending: bool,
    pub arm: String,
    pub late: bool,
    pub label: String,
    pub count: u64,
    pub checks: u64,
    pub writes: u64,
    pub bytes: u64,
    pub order_bps: u64,
    pub wire_ns: u64,
    pub turns: u64,
    pub work: u64,
    pub budget: u64,
    pub caller: u64,
    pub local: u64,
    pub path: String,
    pub stage: u64,
    pub bind: u64,
    pub retry: u64,
    pub returned: u64,
    pub extra: u64,
    pub new_bytes: u64,
}

#[derive(Clone)]
pub(super) struct Window {
    pub shape: String,
    pub ordinal: u64,
    pub record: u64,
    pub useful: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Charges {
    pub stage: u64,
    pub bind: u64,
    pub retry: u64,
    pub returned: u64,
    pub extra: u64,
    pub new_bytes: u64,
}

fn u64_at(value: &Value, key: &str, message: &str) -> Result<u64> {
    value[key].as_u64().ok_or_else(|| invalid(message))
}

pub(super) fn parse_windows(src: &Value) -> Result<Vec<Window>> {
    let raw = src["source"]["windows"]
        .as_array()
        .ok_or_else(|| invalid("missing D063 capture windows"))?;
    check(raw.len() == 10, "changed D063 capture row count")?;
    raw.iter()
        .map(|w| {
            Ok(Window {
                shape: w["shape"]
                    .as_str()
                    .ok_or_else(|| invalid("missing captured shape"))?
                    .into(),
                ordinal: u64_at(w, "ordinal", "missing captured ordinal")?,
                record: u64_at(w, "record_bytes", "missing captured record size")?,
                useful: u64_at(w, "useful_bytes", "missing captured useful bytes")?,
            })
        })
        .collect()
}

fn window<'a>(windows: &'a [Window], shape: &str, ordinal: u64) -> Result<&'a Window> {
    let mut found = windows
        .iter()
        .filter(|w| w.shape == shape && w.ordinal == ordinal);
    let w = found
        .next()
        .ok_or_else(|| invalid("missing captured online window"))?;
    check(found.next().is_none(), "duplicate captured window")?;
    Ok(w)
}

pub(super) fn row_window<'a>(windows: &'a [Window], count: u64, label: &str) -> Result<&'a Window> {
    if count > 1 {
        check(label.starts_with("steady:"), "changed sustained label")?;
        return window(windows, "Guarded", 2);
    }
    check(count == 1, "changed online row count")?;
    let mut found = windows
        .iter()
        .filter(|w| format!("{}:{}", w.shape, w.ordinal) == label);
    let w = found
        .next()
        .ok_or_else(|| invalid("unmatched captured window label"))?;
    check(found.next().is_none(), "duplicate captured window label")?;
    Ok(w)
}

pub(super) fn charges(w: &Window, path: &str) -> Result<Charges> {
    check(w.record >= PAGE, "record smaller than padded page")?;
    let h = w.record - PAGE;
    let later_reply = w.shape == "Reply" && w.ordinal > 0;
    let stage = h
        .checked_mul(STAGE_FACTOR)
        .ok_or_else(|| invalid("online stage overflow"))?;
    let bind = PAGE
        .checked_mul(BIND_FACTOR)
        .ok_or_else(|| invalid("online bind overflow"))?;
    let retry = h
        .checked_mul(RETRY_FACTOR)
        .ok_or_else(|| invalid("online retry overflow"))?;
    let returned = w
        .useful
        .checked_add(u64::from(later_reply) * LATER_REPLY_BYTES)
        .ok_or_else(|| invalid("online return overflow"))?;
    let extra = match path {
        "index" => h
            .checked_add(u64::from(later_reply) * LATER_INDEX_WINDOW_BYTES)
            .and_then(|v| v.checked_mul(2))
            .ok_or_else(|| invalid("online index overflow"))?,
        "view" => w
            .useful
            .checked_mul(2)
            .ok_or_else(|| invalid("online view overflow"))?,
        _ => return Err(invalid("unknown online path")),
    };
    let new_bytes = stage
        .checked_add(bind)
        .and_then(|v| v.checked_add(retry))
        .and_then(|v| v.checked_add(returned))
        .and_then(|v| v.checked_add(extra))
        .ok_or_else(|| invalid("online new bytes overflow"))?;
    Ok(Charges {
        stage,
        bind,
        retry,
        returned,
        extra,
        new_bytes,
    })
}

fn push_rows(space: &Value) -> Result<Vec<DeliveryRow>> {
    let raw = space["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing D067 delivery rows"))?;
    let mut rows = Vec::with_capacity(112);
    for item in raw {
        if item["arm"] != "push" {
            continue;
        }
        let row: DeliveryRow = serde_json::from_value(item.clone())?;
        check(row.arm == "push" && row.count > 0, "invalid push row")?;
        rows.push(row);
    }
    check(rows.len() == 112, "changed D067 push row count")?;
    Ok(rows)
}

pub(super) fn build(space: &Value, src: &Value) -> Result<Vec<Row>> {
    let windows = parse_windows(src)?;
    let old = push_rows(space)?;
    let mut rows = Vec::with_capacity(224);
    for d in old {
        let w = row_window(&windows, d.count, &d.label)?;
        for path in ["index", "view"] {
            let c = charges(w, path)?;
            rows.push(Row {
                g: d.g,
                pending: d.pending,
                arm: d.arm.clone(),
                late: d.late,
                label: d.label.clone(),
                count: d.count,
                checks: d.checks,
                writes: d.writes,
                bytes: d.bytes,
                order_bps: d.order_bps,
                wire_ns: d.wire_ns,
                turns: d.turns,
                work: d.work,
                budget: d.budget,
                caller: d.caller,
                local: d.local,
                path: path.into(),
                stage: c.stage,
                bind: c.bind,
                retry: c.retry,
                returned: c.returned,
                extra: c.extra,
                new_bytes: c.new_bytes,
            });
        }
    }
    check(rows.len() == 224, "lost online row")?;
    Ok(rows)
}

pub(super) fn push_peak(rows: &[Row]) -> Result<u64> {
    let peak = rows
        .iter()
        .map(|r| r.order_bps)
        .max()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("missing online push peak"))?;
    check(peak == PUSH_PEAK, "changed D067 push peak")?;
    Ok(peak)
}
