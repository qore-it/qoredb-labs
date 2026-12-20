//! Sweep the D067 grid with separately rounded D068 online byte work.
use super::super::{Result, check, invalid};
use super::rows::Row;
use super::{CONTEXTS, STEP_NS};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const CHECK_NS: [u64; 3] = [500, 1000, 2000];
const WRITE_NS: [u64; 3] = [500, 1000, 2000];
const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];

#[derive(Serialize, Clone)]
pub(super) struct Cell {
    pub g: u64,
    pub pending: bool,
    pub late: bool,
    pub path: &'static str,
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
    pub max_step_ns: Option<u64>,
    pub next_ns: u64,
    pub binding: String,
    pub cpu_fit: bool,
    pub cold_fit: bool,
    pub one: [bool; 3],
    pub two: [bool; 3],
}

pub(super) use super::delivery::cold_fit;

#[derive(Clone, Copy)]
pub(super) struct Point {
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Case {
    pub g: u64,
    pub pending: bool,
    pub path: &'static str,
    pub late: bool,
}

fn booked(r: &Row, check_ns: u64, write_ns: u64) -> u128 {
    u128::from(r.checks) * u128::from(check_ns) + u128::from(r.writes) * u128::from(write_ns)
}

fn pass_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.work).div_ceil(u128::from(bytes_ns))
}

fn online_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.new_bytes).div_ceil(u128::from(bytes_ns))
}

pub(super) fn used(
    r: &Row,
    check_ns: u64,
    write_ns: u64,
    bytes_ns: u64,
    flight_ns: u64,
    step: u64,
) -> u128 {
    let fixed = u128::from(r.caller)
        + u128::from(r.wire_ns)
        + 2 * u128::from(r.turns) * u128::from(flight_ns)
        + booked(r, check_ns, write_ns)
        + pass_ns(r, bytes_ns)
        + online_ns(r, bytes_ns);
    u128::from(r.local) + u128::from(r.count) * (fixed + u128::from(step))
}

pub(super) fn cpu(r: &Row, check_ns: u64, write_ns: u64, bytes_ns: u64) -> u128 {
    let fixed = u128::from(r.caller)
        + 4 * booked(r, check_ns, write_ns)
        + pass_ns(r, bytes_ns)
        + online_ns(r, bytes_ns);
    u128::from(r.local) + u128::from(r.count) * fixed
}

fn threshold(r: &Row, check_ns: u64, write_ns: u64, bytes_ns: u64, flight_ns: u64) -> Result<i128> {
    check(r.count > 0, "zero online row count")?;
    let fixed = u128::from(r.caller)
        + u128::from(r.wire_ns)
        + 2 * u128::from(r.turns) * u128::from(flight_ns)
        + booked(r, check_ns, write_ns)
        + pass_ns(r, bytes_ns)
        + online_ns(r, bytes_ns);
    let fixed = i128::try_from(fixed).map_err(|_| invalid("online row overflow"))?;
    let room = i128::from(r.budget) - i128::from(r.local);
    Ok(room.div_euclid(i128::from(r.count)) - fixed)
}

pub(super) fn build_cell(case: Case, rows: &[&Row], p: Point, cold_fit: bool) -> Result<Cell> {
    check(rows.len() == 14, "lost online cell row")?;
    let mut cpu_fit = true;
    let mut one_time = [true; 3];
    let mut two_time = [true; 3];
    let mut worst: Option<(i128, usize)> = None;
    for (idx, r) in rows.iter().enumerate() {
        if cpu(r, p.check_ns, p.write_ns, p.bytes_ns) > u128::from(CONTEXTS) * u128::from(r.budget)
        {
            cpu_fit = false;
        }
        for (k, step) in STEP_NS.iter().enumerate() {
            if used(r, p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns, *step)
                > u128::from(r.budget)
            {
                one_time[k] = false;
            }
            let twice = step
                .checked_mul(2)
                .ok_or_else(|| invalid("online force overflow"))?;
            if used(r, p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns, twice)
                > u128::from(r.budget)
            {
                two_time[k] = false;
            }
        }
        let th = threshold(r, p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns)?;
        if worst.is_none_or(|(min, _)| th < min) {
            worst = Some((th, idx));
        }
    }
    let (min_th, worst_idx) = worst.ok_or_else(|| invalid("empty online cell"))?;
    let binding = rows[worst_idx].label.clone();
    let (max_step_ns, next_ns) = if min_th >= 0 {
        let max = u64::try_from(min_th).map_err(|_| invalid("max step overflow"))?;
        let next = max
            .checked_add(1)
            .ok_or_else(|| invalid("next step overflow"))?;
        check(
            rows.iter().all(|r| {
                used(r, p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns, max)
                    <= u128::from(r.budget)
            }),
            "online step boundary failed",
        )?;
        check(
            used(
                rows[worst_idx],
                p.check_ns,
                p.write_ns,
                p.bytes_ns,
                p.flight_ns,
                next,
            ) > u128::from(rows[worst_idx].budget),
            "online next step also fits",
        )?;
        (Some(max), next)
    } else {
        check(
            used(
                rows[worst_idx],
                p.check_ns,
                p.write_ns,
                p.bytes_ns,
                p.flight_ns,
                0,
            ) > u128::from(rows[worst_idx].budget),
            "online zero step fits",
        )?;
        (None, 0)
    };
    let one = [
        one_time[0] && cpu_fit && cold_fit,
        one_time[1] && cpu_fit && cold_fit,
        one_time[2] && cpu_fit && cold_fit,
    ];
    let two = [
        two_time[0] && cpu_fit && cold_fit,
        two_time[1] && cpu_fit && cold_fit,
        two_time[2] && cpu_fit && cold_fit,
    ];
    Ok(Cell {
        g: case.g,
        pending: case.pending,
        late: case.late,
        path: case.path,
        check_ns: p.check_ns,
        write_ns: p.write_ns,
        bytes_ns: p.bytes_ns,
        flight_ns: p.flight_ns,
        max_step_ns,
        next_ns,
        binding,
        cpu_fit,
        cold_fit,
        one,
        two,
    })
}

type CellKey = (u64, bool, bool, &'static str, u64, u64, u64, u64);

fn index_cells(cells: &[Cell]) -> Result<BTreeMap<CellKey, &Cell>> {
    let mut map = BTreeMap::new();
    for c in cells {
        let key = (
            c.g,
            c.pending,
            c.late,
            c.path,
            c.check_ns,
            c.write_ns,
            c.bytes_ns,
            c.flight_ns,
        );
        check(map.insert(key, c).is_none(), "duplicate online cell")?;
    }
    Ok(map)
}

fn lookup<'a>(
    map: &'a BTreeMap<CellKey, &'a Cell>,
    g: u64,
    pending: bool,
    late: bool,
    path: &'static str,
    p: Point,
) -> Option<&'a Cell> {
    map.get(&(
        g,
        pending,
        late,
        path,
        p.check_ns,
        p.write_ns,
        p.bytes_ns,
        p.flight_ns,
    ))
    .copied()
}

fn same_price(
    map: &BTreeMap<CellKey, &Cell>,
    g: u64,
    pending: bool,
    path: &'static str,
    p: Point,
    step: usize,
    two: bool,
) -> bool {
    let fit = |late| {
        lookup(map, g, pending, late, path, p)
            .is_some_and(|c| if two { c.two[step] } else { c.one[step] })
    };
    fit(false) && fit(true)
}

fn counter(c: [usize; 4]) -> Value {
    json!({"both":c[0],"view_only":c[1],"index_only":c[2],"neither":c[3]})
}

pub(super) fn paired_summary(cells: &[Cell]) -> Result<Value> {
    let map = index_cells(cells)?;
    let mut counts = BTreeMap::new();
    for g in [50u64, 100] {
        for pending in [false, true] {
            for step in 0..STEP_NS.len() {
                for force in 0..2 {
                    counts.insert((force, step, g, pending), [0usize; 4]);
                }
            }
        }
    }
    for &(g, pending, late, path, check, write, bytes, flight) in map.keys() {
        if path != "index" || late {
            continue;
        }
        let p = Point {
            check_ns: check,
            write_ns: write,
            bytes_ns: bytes,
            flight_ns: flight,
        };
        for step in 0..STEP_NS.len() {
            for (force, two) in [false, true].into_iter().enumerate() {
                let index = same_price(&map, g, pending, "index", p, step, two);
                let view = same_price(&map, g, pending, "view", p, step, two);
                let category = match (index, view) {
                    (true, true) => 0,
                    (false, true) => 1,
                    (true, false) => 2,
                    (false, false) => 3,
                };
                let slot = counts
                    .get_mut(&(force, step, g, pending))
                    .ok_or_else(|| invalid("unindexed online group"))?;
                slot[category] += 1;
            }
        }
    }
    let mut by_step = Vec::with_capacity(STEP_NS.len());
    for (step, step_ns) in STEP_NS.iter().enumerate() {
        let mut links = Map::new();
        for g in [50u64, 100] {
            let mut pendings = Map::new();
            for (label, pending) in [("serial", false), ("pending", true)] {
                let get = |force: usize| {
                    counts
                        .get(&(force, step, g, pending))
                        .copied()
                        .unwrap_or([0; 4])
                };
                pendings.insert(
                    label.into(),
                    json!({"one":counter(get(0)),"two":counter(get(1))}),
                );
            }
            links.insert(g.to_string(), Value::Object(pendings));
        }
        by_step.push(json!({"step_ns":step_ns,"links":Value::Object(links)}));
    }
    Ok(json!({
        "requires_both_loss_schedules_same_price": true,
        "requires_all_14_rows": true,
        "requires_time_cpu_and_cold": true,
        "by_step": by_step,
    }))
}

pub(super) fn sweep(
    rows: &[Row],
    cold: [(&'static str, [bool; 2]); 2],
) -> Result<(Vec<Cell>, Value)> {
    let mut groups: Vec<(u64, bool)> = vec![];
    for r in rows {
        if !groups.contains(&(r.g, r.pending)) {
            groups.push((r.g, r.pending));
        }
    }
    check(groups.len() == 4, "changed online group count")?;
    let group_count = groups.len() * cold.len() * 2;
    let mut cells = Vec::with_capacity(2304);
    for (g, pending) in groups {
        let g_index = match g {
            50 => 0,
            100 => 1,
            _ => return Err(invalid("unknown online link rate")),
        };
        for &(path, fits) in &cold {
            let cold_fit = fits[g_index];
            for late in [false, true] {
                let selected = rows
                    .iter()
                    .filter(|r| {
                        r.g == g && r.pending == pending && r.path == path && r.late == late
                    })
                    .collect::<Vec<_>>();
                check(selected.len() == 14, "lost online row group")?;
                let case = Case {
                    g,
                    pending,
                    path,
                    late,
                };
                for check_ns in CHECK_NS {
                    for write_ns in WRITE_NS {
                        for bytes_ns in BYTES_NS {
                            for flight_ns in FLIGHT_NS {
                                cells.push(build_cell(
                                    case,
                                    &selected,
                                    Point {
                                        check_ns,
                                        write_ns,
                                        bytes_ns,
                                        flight_ns,
                                    },
                                    cold_fit,
                                )?);
                            }
                        }
                    }
                }
            }
        }
    }
    check(cells.len() == 2304, "lost online cell")?;
    let mut cold_map = Map::new();
    for &(path, fits) in &cold {
        cold_map.insert(path.into(), json!({"50": fits[0], "100": fits[1]}));
    }
    let summary = json!({
        "rows": rows.len(),
        "groups": group_count,
        "cells": cells.len(),
        "steps_ns": STEP_NS,
        "cold_fit": Value::Object(cold_map),
        "joint": paired_summary(&cells)?,
        "axes": {
            "check_ns": CHECK_NS,
            "write_ns": WRITE_NS,
            "bytes_ns": BYTES_NS,
            "flight_ns": FLIGHT_NS,
        },
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
    });
    Ok((cells, summary))
}
