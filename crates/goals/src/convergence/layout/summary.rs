//! Joint both-loss counts, group maxima and D068-style paired counters.
use super::super::{Result, invalid};
use super::cells::{BYTES_NS, CHECK_NS, Cell, FLIGHT_NS, Point, WRITE_NS};
use super::rows::Row;
use super::{ARMS, PATHS, STEP_NS};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

type CellKey = (
    &'static str,
    u64,
    bool,
    bool,
    &'static str,
    u64,
    u64,
    u64,
    u64,
);
type FitKey = (&'static str, &'static str, u64, bool, bool, usize);
type MaxKey = (&'static str, &'static str, u64, bool, bool);

fn index_cells(cells: &[Cell]) -> Result<BTreeMap<CellKey, &Cell>> {
    let mut map = BTreeMap::new();
    for c in cells {
        let key = (
            c.arm,
            c.g,
            c.pending,
            c.late,
            c.path,
            c.check_ns,
            c.write_ns,
            c.bytes_ns,
            c.flight_ns,
        );
        if map.insert(key, c).is_some() {
            return Err(invalid("duplicate layout cell"));
        }
    }
    Ok(map)
}

#[derive(Clone, Copy)]
struct Query {
    arm: &'static str,
    g: u64,
    pending: bool,
    path: &'static str,
    p: Point,
}

fn lookup<'a>(map: &BTreeMap<CellKey, &'a Cell>, q: Query, late: bool) -> Option<&'a Cell> {
    map.get(&(
        q.arm,
        q.g,
        q.pending,
        late,
        q.path,
        q.p.check_ns,
        q.p.write_ns,
        q.p.bytes_ns,
        q.p.flight_ns,
    ))
    .copied()
}

fn both_fit(map: &BTreeMap<CellKey, &Cell>, q: Query, step: usize, two: bool) -> bool {
    let fit =
        |late| lookup(map, q, late).is_some_and(|c| if two { c.two[step] } else { c.one[step] });
    fit(false) && fit(true)
}

fn qualified_max(map: &BTreeMap<CellKey, &Cell>, q: Query, two: bool) -> Option<u64> {
    let early = lookup(map, q, false)?;
    let late = lookup(map, q, true)?;
    if !(early.cpu_fit && early.cold_fit && late.cpu_fit && late.cold_fit) {
        return None;
    }
    let common = early.max_step_ns?.min(late.max_step_ns?);
    Some(if two { common / 2 } else { common })
}

fn step_counts(values: [usize; 3]) -> Value {
    let mut map = Map::new();
    for (idx, step) in STEP_NS.iter().enumerate() {
        map.insert(step.to_string(), json!(values[idx]));
    }
    Value::Object(map)
}

fn fit_set(sets: &BTreeMap<FitKey, Vec<bool>>, key: FitKey) -> Result<&[bool]> {
    sets.get(&key)
        .map(Vec::as_slice)
        .ok_or_else(|| invalid("missing layout fit set"))
}

fn maximum(maxima: &BTreeMap<MaxKey, Option<u64>>, key: MaxKey) -> Result<Option<u64>> {
    maxima
        .get(&key)
        .copied()
        .ok_or_else(|| invalid("missing layout group maximum"))
}

pub(super) fn build(
    rows: &[Row],
    cells: &[Cell],
    cold: &[(&'static str, [bool; 2]); 4],
) -> Result<Value> {
    let map = index_cells(cells)?;
    let mut point_set = BTreeSet::new();
    for &(_, _, _, _, _, check, write, bytes, flight) in map.keys() {
        point_set.insert((check, write, bytes, flight));
    }
    let points = point_set
        .into_iter()
        .map(|(check_ns, write_ns, bytes_ns, flight_ns)| Point {
            check_ns,
            write_ns,
            bytes_ns,
            flight_ns,
        })
        .collect::<Vec<_>>();
    let mut sets: BTreeMap<FitKey, Vec<bool>> = BTreeMap::new();
    let mut maxima: BTreeMap<MaxKey, Option<u64>> = BTreeMap::new();
    for &arm in &ARMS {
        for path in PATHS {
            for g in [50u64, 100] {
                for pending in [false, true] {
                    for two in [false, true] {
                        let mut top: Option<u64> = None;
                        for p in &points {
                            let q = Query {
                                arm,
                                g,
                                pending,
                                path,
                                p: *p,
                            };
                            if let Some(value) = qualified_max(&map, q, two) {
                                top = Some(top.map_or(value, |old| old.max(value)));
                            }
                        }
                        maxima.insert((arm, path, g, pending, two), top);
                        for step in 0..STEP_NS.len() {
                            let fits = points
                                .iter()
                                .map(|p| {
                                    both_fit(
                                        &map,
                                        Query {
                                            arm,
                                            g,
                                            pending,
                                            path,
                                            p: *p,
                                        },
                                        step,
                                        two,
                                    )
                                })
                                .collect::<Vec<_>>();
                            sets.insert((arm, path, g, pending, two, step), fits);
                        }
                    }
                }
            }
        }
    }
    let mut groups = Vec::with_capacity(64);
    for &arm in &ARMS {
        for path in PATHS {
            for g in [50u64, 100] {
                for pending in [false, true] {
                    for (force_idx, two) in [false, true].into_iter().enumerate() {
                        let mut counts = [0usize; 3];
                        let mut added = [0usize; 3];
                        let mut lost = [0usize; 3];
                        for (idx, count) in counts.iter_mut().enumerate() {
                            let fits = fit_set(&sets, (arm, path, g, pending, two, idx))?;
                            let base = fit_set(&sets, ("base", path, g, pending, two, idx))?;
                            *count = fits.iter().filter(|&&fit| fit).count();
                            added[idx] = fits
                                .iter()
                                .zip(base)
                                .filter(|(here, base)| **here && !**base)
                                .count();
                            lost[idx] = fits
                                .iter()
                                .zip(base)
                                .filter(|(here, base)| !**here && **base)
                                .count();
                        }
                        let max = maximum(&maxima, (arm, path, g, pending, two))?;
                        let base_max = maximum(&maxima, ("base", path, g, pending, two))?;
                        groups.push(json!({
                            "arm": arm,
                            "path": path,
                            "link": g,
                            "pending": pending,
                            "force": force_idx + 1,
                            "counts": step_counts(counts),
                            "max_step_ns": max,
                            "added_vs_base": step_counts(added),
                            "lost_vs_base": step_counts(lost),
                            "max_step_added_vs_base": max > base_max,
                            "max_step_lost_vs_base": max < base_max,
                        }));
                    }
                }
            }
        }
    }
    let mut by_step = Vec::with_capacity(STEP_NS.len());
    for (step_idx, step_ns) in STEP_NS.iter().enumerate() {
        let mut arms_map = Map::new();
        for &arm in &ARMS {
            let mut links = Map::new();
            for g in [50u64, 100] {
                let mut pendings = Map::new();
                for (label, pending) in [("serial", false), ("pending", true)] {
                    let mut forces = Map::new();
                    for (force_label, two) in [("one", false), ("two", true)] {
                        let index = fit_set(&sets, (arm, "index", g, pending, two, step_idx))?;
                        let view = fit_set(&sets, (arm, "view", g, pending, two, step_idx))?;
                        let mut counts = [0usize; 4];
                        for (i, v) in index.iter().zip(view) {
                            let slot = match (*i, *v) {
                                (true, true) => 0,
                                (false, true) => 1,
                                (true, false) => 2,
                                (false, false) => 3,
                            };
                            counts[slot] += 1;
                        }
                        forces.insert(
                            force_label.into(),
                            json!({
                                "both": counts[0],
                                "view_only": counts[1],
                                "index_only": counts[2],
                                "neither": counts[3],
                            }),
                        );
                    }
                    pendings.insert(label.into(), Value::Object(forces));
                }
                links.insert(g.to_string(), Value::Object(pendings));
            }
            arms_map.insert(arm.into(), Value::Object(links));
        }
        by_step.push(json!({"step_ns": step_ns, "arms": Value::Object(arms_map)}));
    }
    let mut group_set = BTreeSet::new();
    for c in cells {
        group_set.insert((c.arm, c.g, c.pending, c.path, c.late));
    }
    let mut cold_map = Map::new();
    for &(arm, fits) in cold {
        cold_map.insert(arm.into(), json!({"50": fits[0], "100": fits[1]}));
    }
    Ok(json!({
        "rows": rows.len(),
        "groups": group_set.len(),
        "cells": cells.len(),
        "steps_ns": STEP_NS,
        "cold_fit": Value::Object(cold_map),
        "joint": {
            "requires_both_loss_schedules_same_price": true,
            "requires_all_14_rows": true,
            "requires_time_cpu_and_cold": true,
            "steps_ns": STEP_NS,
            "groups": groups,
            "by_step": by_step,
        },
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
    }))
}
