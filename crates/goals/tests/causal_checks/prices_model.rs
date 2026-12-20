//! Independent row evaluation for D072 application-phase handoff.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const CHECK_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const WRITE_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
pub(super) const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];
pub(super) const VOTE_NS: [u64; 3] = [16_000, 32_000, 646_641];
pub(super) const LOCAL_NS: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub(super) const ARMS: [&str; 4] = ["complete", "private", "rebuild", "stream"];
pub(super) const SEAL_PERIOD: u64 = 3;
pub(super) const COMBINED_EXTRA_BYTES: i128 = 225_280;
pub(super) const ROTATION_BYTES: i128 = 31_232;
pub(super) const WINDOW_ELAPSED: i128 = 1_500;
pub(super) const WINDOW_CPU: i128 = 3_000;
pub(super) const SUPPORT_DENOM: i128 = 800_000_000;
pub(super) const CONTEXTS: i128 = 4;
pub(super) const D070_HOT: i128 = 2_469_986_304;
pub(super) const D070_AUDIT: i128 = 82_332_877;
pub(super) const D070_REPAIR: i128 = 117_618_396;
pub(super) const D070_SEARCH: i128 = 835_584_000;
pub(super) const LAYOUT_SHA: &str =
    "343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6";
pub(super) const PRICES_SHA: &str =
    "4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322";

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub(super) label: String,
    pub(super) g: u64,
    pub(super) pending: bool,
    pub(super) late: bool,
    pub(super) budget: u64,
    pub(super) count: u64,
    pub(super) checks: u64,
    pub(super) turns: u64,
    pub(super) caller: u64,
    pub(super) local: u64,
    pub(super) wire_ns: u64,
    pub(super) work: u64,
    pub(super) online: u64,
    pub(super) extra: u64,
    pub(super) h: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Point {
    pub(super) check_ns: u64,
    pub(super) write_ns: u64,
    pub(super) bytes_ns: u64,
    pub(super) flight_ns: u64,
}

fn u(v: &Value, k: &str) -> Result<u64, String> {
    v[k].as_u64().ok_or_else(|| format!("missing {k}"))
}

fn b(v: &Value, k: &str) -> Result<bool, String> {
    v[k].as_bool().ok_or_else(|| format!("missing {k}"))
}

fn ceil(num: i128, den: i128) -> Result<i128, String> {
    if den <= 0 || num < 0 {
        return Err("invalid positive division".into());
    }
    Ok((num + den - 1) / den)
}

fn parse_row(v: &Value) -> Result<Row, String> {
    let extra = u(v, "extra")?;
    if extra % 2 != 0 {
        return Err("odd D069 Base Index extra".into());
    }
    let h = extra / 2 - 4_096;
    if !matches!(h, 16_384 | 20_480) || extra != 2 * h + 8_192 {
        return Err("unexpected D069 Base Index padded H".into());
    }
    let checks = u(v, "checks")?;
    let turns = u(v, "turns")?;
    if checks == 0 || turns != checks + 3 {
        return Err("invalid D069 Base Index turns".into());
    }
    let row = Row {
        label: v["label"].as_str().ok_or("missing label")?.into(),
        g: u(v, "g")?,
        pending: b(v, "pending")?,
        late: b(v, "late")?,
        budget: u(v, "budget")?,
        count: u(v, "count")?,
        checks,
        turns,
        caller: u(v, "caller")?,
        local: u(v, "local")?,
        wire_ns: u(v, "wire_ns")?,
        work: u(v, "work")?,
        online: u(v, "online")?,
        extra,
        h,
    };
    if !matches!(row.g, 50 | 100)
        || row.count == 0
        || row.budget == 0
        || row.label.is_empty()
        || u(v, "auth_ns")? != 0
    {
        return Err("invalid D069 Base Index row".into());
    }
    Ok(row)
}

pub(super) type RowGroups = BTreeMap<(u64, bool, bool), Vec<Row>>;
pub(super) type PointGrid = BTreeMap<(u64, bool), Vec<Point>>;

pub(super) fn parse(q: &Value) -> Result<(RowGroups, PointGrid), String> {
    if q["schema"] != "qoredb-goals/layout-space/v1" {
        return Err("wrong D069 layout schema".into());
    }
    let raw_rows = q["rows"].as_array().ok_or("missing D069 rows")?;
    let raw_cells = q["cells"].as_array().ok_or("missing D069 cells")?;
    if raw_rows.len() != 896 || raw_cells.len() != 9_216 {
        return Err("changed D069 layout cardinality".into());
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
        return Err("changed D069 Base/Index row cardinality".into());
    }
    let mut grid = BTreeSet::new();
    for check_ns in CHECK_NS {
        for write_ns in WRITE_NS {
            for bytes_ns in BYTES_NS {
                for flight_ns in FLIGHT_NS {
                    grid.insert(Point {
                        check_ns,
                        write_ns,
                        bytes_ns,
                        flight_ns,
                    });
                }
            }
        }
    }
    if grid.len() != 144 {
        return Err("changed D072 price grid".into());
    }
    let mut cells: BTreeMap<(u64, bool, bool), BTreeSet<Point>> = BTreeMap::new();
    let mut cell_count = 0usize;
    for v in raw_cells {
        if v["arm"] != "base" || v["path"] != "index" {
            continue;
        }
        let point = Point {
            check_ns: u(v, "check_ns")?,
            write_ns: u(v, "write_ns")?,
            bytes_ns: u(v, "bytes_ns")?,
            flight_ns: u(v, "flight_ns")?,
        };
        if !grid.contains(&point) {
            return Err("D069 cell outside frozen grid".into());
        }
        cell_count += 1;
        if !cells
            .entry((u(v, "g")?, b(v, "pending")?, b(v, "late")?))
            .or_default()
            .insert(point)
        {
            return Err("duplicate D069 grid point".into());
        }
    }
    if cell_count != 1_152 {
        return Err("changed D069 Base/Index grid cardinality".into());
    }
    let mut points = BTreeMap::new();
    for g in [50u64, 100] {
        for pending in [false, true] {
            let early = cells
                .get(&(g, pending, false))
                .ok_or("missing early grid")?;
            let late = cells.get(&(g, pending, true)).ok_or("missing late grid")?;
            if *early != grid || *late != grid {
                return Err("incomplete D069 Base/Index grid".into());
            }
            points.insert((g, pending), early.iter().copied().collect::<Vec<_>>());
        }
    }
    Ok((rows, points))
}

#[derive(Clone, Copy)]
pub(super) struct Limit {
    pub(super) max: Option<u64>,
    pub(super) cpu_binding: bool,
    pub(super) fits: [bool; 4],
    pub(super) equal: bool,
}

fn coefficients(
    row: &Row,
    point: Point,
    arm: &str,
    vote: u64,
) -> Result<(i128, i128, i128, i128), String> {
    let control = arm == "complete" || arm == "private";
    let install = if control { 2i128 } else { 0i128 };
    let rate = i128::from(point.bytes_ns);
    let count = i128::from(row.count);
    let budget = i128::from(row.budget);
    let booked = i128::from(row.checks) * i128::from(point.check_ns)
        + i128::from(row.turns - row.checks) * i128::from(point.write_ns);
    let work = ceil(i128::from(row.work), rate)?;
    let online_bytes = if arm == "stream" {
        i128::from(row.online)
            .checked_sub(4 * i128::from(row.h))
            .ok_or("stream online below 4H")?
    } else {
        i128::from(row.online)
    };
    let online = ceil(online_bytes, rate)?;
    let extra_bytes = if control { i128::from(row.extra) } else { 0 };
    let extra = ceil(extra_bytes, rate)?;
    let caller = i128::from(row.caller);
    let wire = i128::from(row.wire_ns);
    let flight = i128::from(point.flight_ns);
    let write = i128::from(point.write_ns);
    let turns = i128::from(row.turns);
    let fixed_elapsed = caller + wire + 2 * flight * turns + booked + work + online + extra;
    let fixed_cpu = caller + 4 * booked + work + online + extra;
    let extra_work = ceil(COMBINED_EXTRA_BYTES, rate)?;
    let rotation = ceil(ROTATION_BYTES * 8, i128::from(row.g))?;
    let per_elapsed = fixed_elapsed
        + extra_work
        + rotation
        + 2 * flight
        + write
        + WINDOW_ELAPSED
        + i128::from(vote);
    let per_cpu = fixed_cpu + extra_work + 4 * write + WINDOW_CPU;
    let support_ns = ceil(D070_HOT + D070_AUDIT + D070_REPAIR + 2 * D070_SEARCH, rate)?;
    let support_cpu = ceil(support_ns * budget, SUPPORT_DENOM)?;
    let time0 = i128::from(row.local) + count * per_elapsed;
    let cpu0 = i128::from(row.local) + count * per_cpu + support_cpu;
    let blocks = ceil(count, i128::from(SEAL_PERIOD))?;
    let slope = count * (1 + install) + blocks;
    Ok((time0, cpu0, slope, 2 * slope))
}

fn row_fits(row: &Row, coeff: (i128, i128, i128, i128), local: u64) -> bool {
    let d = i128::from(local);
    let (time0, cpu0, time_slope, cpu_slope) = coeff;
    time0 + time_slope * d <= i128::from(row.budget)
        && cpu0 + cpu_slope * d <= CONTEXTS * i128::from(row.budget)
}

pub(super) fn evaluate(
    rows: &[Row],
    point: Point,
    arm: &str,
    vote: u64,
) -> Result<(Limit, usize), String> {
    if rows.len() != 14 {
        return Err("lost D072 workload row".into());
    }
    let mut coeffs = Vec::with_capacity(rows.len());
    for row in rows {
        coeffs.push(coefficients(row, point, arm, vote)?);
    }
    let mut worst: Option<(i128, usize, bool)> = None;
    for (index, (row, &coeff)) in rows.iter().zip(&coeffs).enumerate() {
        let (time0, cpu0, time_slope, cpu_slope) = coeff;
        let budget = i128::from(row.budget);
        let tb = (budget - time0).div_euclid(time_slope);
        let cb = (CONTEXTS * budget - cpu0).div_euclid(cpu_slope);
        let bound = tb.min(cb);
        let cpu_binding = cb < tb;
        if worst.is_none_or(|(old, _, _)| bound < old) {
            worst = Some((bound, index, cpu_binding));
        }
    }
    let (bound, worst_index, cpu_binding) = worst.ok_or("empty workload")?;
    let max = u64::try_from(bound).ok();
    let next = max.map_or(0, |n| n + 1);
    let all_fit = |local: u64| {
        rows.iter()
            .zip(&coeffs)
            .all(|(row, &c)| row_fits(row, c, local))
    };
    if all_fit(0) != max.is_some() {
        return Err("zero boundary disagrees".into());
    }
    let mut checks = 2usize;
    if let Some(last) = max {
        if !all_fit(last) {
            return Err("last fit substitution failed".into());
        }
        if all_fit(next) {
            return Err("first failing neighbour fits".into());
        }
        if row_fits(&rows[worst_index], coeffs[worst_index], next) {
            return Err("binding row fits next neighbour".into());
        }
        checks += 3;
    } else {
        if row_fits(&rows[worst_index], coeffs[worst_index], 0) {
            return Err("binding row fits zero".into());
        }
        checks += 1;
    }
    let mut fits = [false; 4];
    for (index, &local) in LOCAL_NS.iter().enumerate() {
        let pass = all_fit(local);
        if pass != max.is_some_and(|last| last >= local) {
            return Err("local menu disagrees with threshold".into());
        }
        fits[index] = pass;
        checks += 1;
    }
    let pass = all_fit(vote);
    if pass != max.is_some_and(|last| last >= vote) {
        return Err("equal-service check disagrees with threshold".into());
    }
    checks += 1;
    Ok((
        Limit {
            max,
            cpu_binding,
            fits,
            equal: pass,
        },
        checks,
    ))
}
