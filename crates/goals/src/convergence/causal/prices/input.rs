use super::*;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize)]
struct RawRow {
    label: String,
    g: u64,
    pending: bool,
    late: bool,
    budget: u64,
    count: u64,
    checks: u64,
    turns: u64,
    caller: u64,
    local: u64,
    work: u64,
    online: u64,
    extra: u64,
    auth_ns: u64,
    wire_ns: u64,
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub label: String,
    pub g: u64,
    pub pending: bool,
    pub late: bool,
    pub budget: u64,
    pub count: u64,
    pub checks: u64,
    pub turns: u64,
    pub caller: u64,
    pub local: u64,
    pub wire_ns: u64,
    pub work: u64,
    pub online: u64,
    pub extra: u64,
    pub h: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct GridPoint {
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
}

pub(super) struct CaseData {
    pub early: Vec<Row>,
    pub late: Vec<Row>,
    pub points: Vec<GridPoint>,
}

pub(super) struct LayoutData {
    pub cases: BTreeMap<(u64, bool), CaseData>,
}

pub(super) fn padded_h(extra: u64) -> Result<u64> {
    check(extra.is_multiple_of(2), "odd D069 Base Index extra charge")?;
    let half = extra / 2;
    check(half >= 4_096, "D069 Base Index extra below header")?;
    let h = half - 4_096;
    check(
        matches!(h, 16_384 | 20_480),
        "unexpected D069 Base Index padded H",
    )?;
    Ok(h)
}

fn parse_row(value: Value) -> Result<Row> {
    let raw: RawRow = serde_json::from_value(value)?;
    check(
        matches!(raw.g, 50 | 100)
            && raw.count > 0
            && raw.budget > 0
            && raw.checks > 0
            && raw.turns
                == raw
                    .checks
                    .checked_add(3)
                    .ok_or_else(|| invalid("row turns overflow"))?
            && !raw.label.is_empty()
            && raw.auth_ns == 0,
        "invalid D069 Base Index row",
    )?;
    let h = padded_h(raw.extra)?;
    check(
        raw.extra == 2 * h + 8_192,
        "changed D069 Base Index ledger extra",
    )?;
    Ok(Row {
        label: raw.label,
        g: raw.g,
        pending: raw.pending,
        late: raw.late,
        budget: raw.budget,
        count: raw.count,
        checks: raw.checks,
        turns: raw.turns,
        caller: raw.caller,
        local: raw.local,
        wire_ns: raw.wire_ns,
        work: raw.work,
        online: raw.online,
        extra: raw.extra,
        h,
    })
}

fn num(value: &Value, key: &str, message: &str) -> Result<u64> {
    value[key].as_u64().ok_or_else(|| invalid(message))
}

fn boolean(value: &Value, key: &str, message: &str) -> Result<bool> {
    value[key].as_bool().ok_or_else(|| invalid(message))
}

fn grid_points() -> Result<BTreeSet<GridPoint>> {
    let mut points = BTreeSet::new();
    for check_ns in CHECK_NS {
        for write_ns in WRITE_NS {
            for bytes_ns in BYTES_NS {
                for flight_ns in FLIGHT_NS {
                    points.insert(GridPoint {
                        check_ns,
                        write_ns,
                        bytes_ns,
                        flight_ns,
                    });
                }
            }
        }
    }
    check(points.len() == 144, "changed price axis menu")?;
    Ok(points)
}

pub(super) fn parse_layout(layout: &Value) -> Result<LayoutData> {
    check(
        layout["schema"] == "qoredb-goals/layout-space/v1",
        "wrong D069 layout schema",
    )?;
    let raw_rows = layout["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing D069 rows"))?;
    let raw_cells = layout["cells"]
        .as_array()
        .ok_or_else(|| invalid("missing D069 cells"))?;
    let mut row_groups: BTreeMap<(u64, bool, bool), Vec<Row>> = BTreeMap::new();
    for value in raw_rows {
        if value["arm"] == "base" && value["path"] == "index" {
            let row = parse_row(value.clone())?;
            row_groups
                .entry((row.g, row.pending, row.late))
                .or_default()
                .push(row);
        }
    }
    check(
        row_groups.len() == 8 && row_groups.values().all(|rows| rows.len() == 14),
        "changed D069 Base/Index row cardinality",
    )?;
    check(
        row_groups.values().map(Vec::len).sum::<usize>() == 112,
        "changed D069 Base/Index row total",
    )?;
    let expected = grid_points()?;
    let mut cell_groups: BTreeMap<(u64, bool, bool), BTreeSet<GridPoint>> = BTreeMap::new();
    let mut selected_cells = 0usize;
    for value in raw_cells {
        if value["arm"] == "base" && value["path"] == "index" {
            let g = num(value, "g", "missing D069 cell link")?;
            let pending = boolean(value, "pending", "missing D069 pending flag")?;
            let late = boolean(value, "late", "missing D069 loss flag")?;
            check(matches!(g, 50 | 100), "unknown D069 cell link")?;
            let point = GridPoint {
                check_ns: num(value, "check_ns", "missing D069 check price")?,
                write_ns: num(value, "write_ns", "missing D069 write price")?,
                bytes_ns: num(value, "bytes_ns", "missing D069 byte price")?,
                flight_ns: num(value, "flight_ns", "missing D069 flight price")?,
            };
            check(
                expected.contains(&point),
                "D069 cell point outside frozen grid",
            )?;
            check(
                cell_groups
                    .entry((g, pending, late))
                    .or_default()
                    .insert(point),
                "duplicate D069 grid point",
            )?;
            selected_cells += 1;
        }
    }
    check(
        selected_cells == 1_152 && cell_groups.len() == 8,
        "changed D069 Base/Index grid cardinality",
    )?;
    let mut cases = BTreeMap::new();
    for g in [50u64, 100] {
        for pending in [false, true] {
            let early = row_groups
                .get(&(g, pending, false))
                .ok_or_else(|| invalid("missing D069 early rows"))?;
            let late = row_groups
                .get(&(g, pending, true))
                .ok_or_else(|| invalid("missing D069 late rows"))?;
            let early_points = cell_groups
                .get(&(g, pending, false))
                .ok_or_else(|| invalid("missing D069 early grid"))?;
            let late_points = cell_groups
                .get(&(g, pending, true))
                .ok_or_else(|| invalid("missing D069 late grid"))?;
            check(
                *early_points == expected && *late_points == expected,
                "incomplete D069 Base/Index grid",
            )?;
            cases.insert(
                (g, pending),
                CaseData {
                    early: early.clone(),
                    late: late.clone(),
                    points: early_points.iter().copied().collect(),
                },
            );
        }
    }
    check(cases.len() == 4, "changed D069 Base/Index cases")?;
    Ok(LayoutData { cases })
}
