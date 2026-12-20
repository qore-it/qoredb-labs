use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const CHECK_NS: [u64; 3] = [500, 1000, 2000];
pub(crate) const WRITE_NS: [u64; 3] = [500, 1000, 2000];
pub(crate) const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
pub(crate) const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];
pub(crate) const VOTE_NS: [u64; 3] = [16_000, 32_000, 646_641];
pub(crate) const LOCAL_NS: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub(crate) const CADENCES: [u64; 3] = [1, 3, 8];
pub(crate) const NATIVE_CAPS: [u64; 4] = [0, 1024, 1536, 2048];
pub(crate) const PRIVATE_CAPS: [u64; 1] = [0];
pub(crate) const WARM_BODY_PAGE_MAX: u64 = 24_576;
pub(crate) const EMBEDDED_TRAILER: u64 = 4_096;
pub(crate) const WARM_MAX: u64 = WARM_BODY_PAGE_MAX + EMBEDDED_TRAILER;
pub(crate) const TERMINAL_RECEIPT_MAX: u64 = 2_048;
pub(crate) const INHERITED_VOTER_BYTES: u64 = 65_536;
pub(crate) const EXTRA_BYTE_BASE: u64 = 4 * WARM_MAX + 32_768 + 8_192 + 4_096;
pub(crate) const ACTIVATION_NS: u64 = 500;
pub(crate) const OBSERVATION_NS: u64 = 1_000;
pub(crate) const PRIVATE_STAGES: i128 = 2;
pub(crate) const SUPPORT_DENOMINATOR: i128 = 800_000_000;
pub(crate) const COLD_HOT: u64 = 2_469_986_304;
pub(crate) const COLD_AUDIT: u64 = 82_332_877;
pub(crate) const COLD_REPAIR: u64 = 117_618_396;
pub(crate) const COLD_SEARCH: u64 = 835_584_000;

fn u(v: &Value, k: &str) -> Result<u64, String> {
    v.get(k)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing {k}"))
}
fn b(v: &Value, k: &str) -> Result<bool, String> {
    v.get(k)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("missing {k}"))
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v.get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing {k}"))
}

#[derive(Clone)]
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
    pub work: u64,
    pub online: u64,
    pub extra: u64,
    pub auth_ns: u64,
    pub wire_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Point {
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
}

fn grid() -> BTreeSet<Point> {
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
    set
}

pub(crate) struct Parsed {
    pub rows: BTreeMap<(u64, bool, bool), Vec<Row>>,
    pub points: BTreeMap<(u64, bool, bool), Vec<Point>>,
    pub base_rows: usize,
    pub base_cells: usize,
}

pub(crate) fn parse_q(q: &Value) -> Result<Parsed, String> {
    if text(q, "schema")? != "qoredb-goals/layout-space/v1" {
        return Err("wrong D069 layout schema".into());
    }
    let raw_rows = q
        .get("rows")
        .and_then(Value::as_array)
        .ok_or("missing D069 rows")?;
    let raw_cells = q
        .get("cells")
        .and_then(Value::as_array)
        .ok_or("missing D069 cells")?;
    if raw_rows.len() != 896 || raw_cells.len() != 9216 {
        return Err("changed D069 layout cardinality".into());
    }
    let mut rows: BTreeMap<(u64, bool, bool), Vec<Row>> = BTreeMap::new();
    let mut base_rows = 0usize;
    for v in raw_rows {
        if text(v, "arm")? != "base" || text(v, "path")? != "view" {
            continue;
        }
        let row = Row {
            label: text(v, "label")?.into(),
            g: u(v, "g")?,
            pending: b(v, "pending")?,
            late: b(v, "late")?,
            budget: u(v, "budget")?,
            count: u(v, "count")?,
            checks: u(v, "checks")?,
            turns: u(v, "turns")?,
            caller: u(v, "caller")?,
            local: u(v, "local")?,
            work: u(v, "work")?,
            online: u(v, "online")?,
            extra: u(v, "extra")?,
            auth_ns: u(v, "auth_ns")?,
            wire_ns: u(v, "wire_ns")?,
        };
        if !matches!(row.g, 50 | 100)
            || row.count == 0
            || row.budget == 0
            || row.label.is_empty()
            || row.turns != row.checks + 3
        {
            return Err("invalid D069 Base/View row".into());
        }
        base_rows += 1;
        rows.entry((row.g, row.pending, row.late))
            .or_default()
            .push(row);
    }
    if rows.len() != 8 || rows.values().any(|rs| rs.len() != 14) || base_rows != 112 {
        return Err("changed D069 Base/View row cardinality".into());
    }
    let grid = grid();
    if grid.len() != 144 {
        return Err("changed D069 grid".into());
    }
    let mut cells: BTreeMap<(u64, bool, bool), BTreeSet<Point>> = BTreeMap::new();
    let mut base_cells = 0usize;
    for v in raw_cells {
        if text(v, "arm")? != "base" || text(v, "path")? != "view" {
            continue;
        }
        let g = u(v, "g")?;
        let point = Point {
            check_ns: u(v, "check_ns")?,
            write_ns: u(v, "write_ns")?,
            bytes_ns: u(v, "bytes_ns")?,
            flight_ns: u(v, "flight_ns")?,
        };
        if !matches!(g, 50 | 100) || !grid.contains(&point) {
            return Err("D069 cell point outside frozen grid".into());
        }
        base_cells += 1;
        if !cells
            .entry((g, b(v, "pending")?, b(v, "late")?))
            .or_default()
            .insert(point)
        {
            return Err("duplicate D069 grid point".into());
        }
    }
    if base_cells != 1152 || cells.len() != 8 {
        return Err("changed D069 Base/View grid cardinality".into());
    }
    for set in cells.values() {
        if *set != grid {
            return Err("incomplete D069 Base/View grid".into());
        }
    }
    let mut points = BTreeMap::new();
    for g in [50u64, 100] {
        for pending in [false, true] {
            let early = cells
                .get(&(g, pending, false))
                .ok_or("missing D069 early grid")?;
            let late = cells
                .get(&(g, pending, true))
                .ok_or("missing D069 late grid")?;
            if *early != *late || early.len() != 144 {
                return Err("changed D069 loss grid".into());
            }
            points.insert((g, pending, false), early.iter().copied().collect());
        }
    }
    Ok(Parsed {
        rows,
        points,
        base_rows,
        base_cells,
    })
}
