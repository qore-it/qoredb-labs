use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const CHECK_NS: [u64; 3] = [500, 1000, 2000];
pub(crate) const WRITE_NS: [u64; 3] = [500, 1000, 2000];
pub(crate) const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
pub(crate) const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];
pub(crate) const VOTES: [u64; 3] = [16_000, 32_000, 646_641];
pub(crate) const LOCAL: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub(crate) const ARMS: [&str; 6] = ["view", "index", "copy", "fields", "wide", "extra"];
pub(crate) const TABLE_BYTES: u64 = 32 * 48;
pub(crate) const VIEW_BYTES: u64 = 1_024;
pub(crate) const POINT_BYTES: u64 = 2_048;
pub(crate) const EDIT_BYTES: u64 = 1_024;
pub(crate) const PASSES: u64 = 3;

#[derive(Clone, Debug)]
pub(crate) struct Row {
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
pub(crate) struct Point {
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
}

impl Point {
    pub(crate) fn tuple(self) -> [u64; 4] {
        [self.check_ns, self.write_ns, self.bytes_ns, self.flight_ns]
    }
}

pub(crate) struct CaseData {
    pub early: Vec<Row>,
    pub late: Vec<Row>,
    pub points: Vec<Point>,
}

pub(crate) struct LayoutData {
    pub cases: BTreeMap<(u64, bool), CaseData>,
}

fn num(v: &Value, k: &str) -> Result<u64, String> {
    v[k].as_u64().ok_or_else(|| format!("missing {k}"))
}

fn flag(v: &Value, k: &str) -> Result<bool, String> {
    v[k].as_bool().ok_or_else(|| format!("missing {k}"))
}

fn parse_row(v: &Value) -> Result<Row, String> {
    let extra = num(v, "extra")?;
    if extra % 2 != 0 {
        return Err("odd D069 extra".into());
    }
    let h = extra / 2 - 4_096;
    if !matches!(h, 16_384 | 20_480) || extra != 2 * h + 8_192 {
        return Err("unexpected D069 padded H".into());
    }
    let label = v["label"].as_str().ok_or("missing label")?.to_string();
    let expected_h =
        if label.starts_with("steady:") || matches!(label.as_str(), "Guarded:1" | "Guarded:2") {
            16_384
        } else {
            20_480
        };
    if h != expected_h || num(v, "auth_ns")? != 0 {
        return Err("unexpected D069 H or auth charge".into());
    }
    let checks = num(v, "checks")?;
    let turns = num(v, "turns")?;
    let g = num(v, "g")?;
    let count = num(v, "count")?;
    let budget = num(v, "budget")?;
    if !matches!(g, 50 | 100)
        || checks == 0
        || turns != checks + 3
        || count == 0
        || budget == 0
        || label.is_empty()
    {
        return Err("invalid D069 Base/Index row".into());
    }
    Ok(Row {
        label,
        g,
        pending: flag(v, "pending")?,
        late: flag(v, "late")?,
        budget,
        count,
        checks,
        turns,
        caller: num(v, "caller")?,
        local: num(v, "local")?,
        wire_ns: num(v, "wire_ns")?,
        work: num(v, "work")?,
        online: num(v, "online")?,
        extra,
        h,
    })
}

pub(crate) fn grid_points() -> Vec<Point> {
    let mut set = BTreeSet::new();
    for check_ns in CHECK_NS {
        for write_ns in WRITE_NS {
            for bytes_ns in BYTES_NS {
                for flight_ns in FLIGHT_NS {
                    set.insert(Point {
                        check_ns,
                        write_ns,
                        bytes_ns,
                        flight_ns,
                    });
                }
            }
        }
    }
    set.into_iter().collect()
}

pub(crate) fn parse_layout(layout: &Value) -> Result<LayoutData, String> {
    if layout["schema"] != "qoredb-goals/layout-space/v1" {
        return Err("wrong D069 layout schema".into());
    }
    let raw_rows = layout["rows"].as_array().ok_or("missing D069 rows")?;
    let raw_cells = layout["cells"].as_array().ok_or("missing D069 cells")?;
    if raw_rows.len() != 896 || raw_cells.len() != 9_216 {
        return Err("changed D069 cardinality".into());
    }
    let mut rows: BTreeMap<(u64, bool, bool), Vec<Row>> = BTreeMap::new();
    let mut row_count = 0usize;
    for v in raw_rows {
        if v["arm"] != "base" || v["path"] != "index" {
            continue;
        }
        let row = parse_row(v)?;
        row_count += 1;
        rows.entry((row.g, row.pending, row.late))
            .or_default()
            .push(row);
    }
    if row_count != 112 || rows.len() != 8 || rows.values().any(|group| group.len() != 14) {
        return Err("changed D069 Base/Index rows".into());
    }
    let expected = grid_points();
    if expected.len() != 144 {
        return Err("changed price grid".into());
    }
    let mut cells: BTreeMap<(u64, bool, bool), BTreeSet<Point>> = BTreeMap::new();
    let mut cell_count = 0usize;
    for v in raw_cells {
        if v["arm"] != "base" || v["path"] != "index" {
            continue;
        }
        let g = num(v, "g")?;
        if !matches!(g, 50 | 100) {
            return Err("unknown D069 cell link".into());
        }
        let point = Point {
            check_ns: num(v, "check_ns")?,
            write_ns: num(v, "write_ns")?,
            bytes_ns: num(v, "bytes_ns")?,
            flight_ns: num(v, "flight_ns")?,
        };
        if !expected.contains(&point) {
            return Err("D069 cell outside grid".into());
        }
        cell_count += 1;
        if !cells
            .entry((g, flag(v, "pending")?, flag(v, "late")?))
            .or_default()
            .insert(point)
        {
            return Err("duplicate D069 grid point".into());
        }
    }
    if cell_count != 1_152 || cells.len() != 8 {
        return Err("changed D069 Base/Index cells".into());
    }
    let mut cases = BTreeMap::new();
    for g in [50u64, 100] {
        for pending in [false, true] {
            let early = rows
                .get(&(g, pending, false))
                .ok_or("missing D069 early rows")?
                .clone();
            let late = rows
                .get(&(g, pending, true))
                .ok_or("missing D069 late rows")?
                .clone();
            let early_points = cells
                .get(&(g, pending, false))
                .ok_or("missing D069 early grid")?;
            let late_points = cells
                .get(&(g, pending, true))
                .ok_or("missing D069 late grid")?;
            let expected_set: BTreeSet<Point> = expected.iter().copied().collect();
            if *early_points != expected_set || *late_points != expected_set {
                return Err("incomplete D069 Base/Index grid".into());
            }
            cases.insert(
                (g, pending),
                CaseData {
                    early,
                    late,
                    points: expected.clone(),
                },
            );
        }
    }
    Ok(LayoutData { cases })
}

pub(crate) fn adjust_rows(rows: &[Row], arm: &str) -> Result<Vec<Row>, String> {
    if !ARMS.contains(&arm) {
        return Err("unknown reader arm".into());
    }
    rows.iter().map(|row| adjust_row(row, arm)).collect()
}

fn adjust_row(row: &Row, arm: &str) -> Result<Row, String> {
    let h = row.h;
    let useful = match h {
        16_384 => 9_440,
        20_480 => 15_104,
        _ => return Err("unpriced input tier".into()),
    };
    let later = matches!(row.label.as_str(), "Reply:1" | "Reply:2");
    let inherited = 10 * h + 16_384 + useful + if later { 472 + 40_960 } else { 0 };
    if row.online != inherited {
        return Err("unexpected D068 reader charge".into());
    }
    let mut out = row.clone();
    if arm != "copy" {
        out.work = row
            .work
            .checked_sub(h + 4_096)
            .ok_or("copy below ownership bound")?;
    }
    let views = (1 + if later { 8 } else { 0 }) * VIEW_BYTES;
    let (exchange, edits) = if arm == "wide" {
        (
            views + 32_768 + if later { 8_192 } else { 0 },
            28_672 + if later { 4_096 } else { 0 },
        )
    } else {
        (
            views + h + if later { POINT_BYTES } else { 0 },
            h + if later { EDIT_BYTES } else { 0 },
        )
    };
    let visits = match arm {
        "view" => 2 * useful,
        "index" => 2 * h + if later { 40_960 } else { 0 },
        "copy" | "fields" | "wide" | "extra" => {
            edits + 3 * TABLE_BYTES + if arm == "extra" { h } else { 0 }
        }
        _ => return Err("unknown reader arm".into()),
    };
    out.online = 4 * h + 16_384 + PASSES * exchange + visits;
    out.extra = 0;
    Ok(out)
}
