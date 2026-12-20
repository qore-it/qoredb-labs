use super::super::{Result, check, invalid};
use super::rows::Row;
use super::{CONTEXTS, STEP_NS};
use serde::Serialize;
use serde_json::{Value, json};

const CHECK_NS: [u64; 3] = [500, 1000, 2000];
const WRITE_NS: [u64; 3] = [500, 1000, 2000];
const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];

#[derive(Serialize, Clone)]
pub(super) struct Cell {
    pub g: u64,
    pub pending: bool,
    pub arm: String,
    pub late: bool,
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
    pub max_step_ns: Option<u64>,
    pub next_ns: u64,
    pub binding: String,
    pub cpu_fit: bool,
    pub cold_fit: bool,
    pub fits: [bool; 3],
}

fn shared_points<'a>(
    report: &'a Value,
    route: &str,
    service: u64,
    gbps: u64,
) -> Result<&'a Vec<Value>> {
    check(
        report["schema"] == "qoredb-goals/upstream-owner-reprice/v1",
        "not a D067 cold reprice",
    )?;
    let prices = report["prices"]
        .as_array()
        .ok_or_else(|| invalid("missing cold prices"))?;
    let mut found = None;
    for entry in prices {
        if entry["route"] == route
            && entry["priority"] == "foreground"
            && entry["service"] == json!(service)
            && entry["shared_gbps"] == json!(gbps)
        {
            check(found.is_none(), "duplicate cold control")?;
            found = Some(entry);
        }
    }
    let entry = found.ok_or_else(|| invalid("missing cold control"))?;
    entry["points"]
        .as_array()
        .ok_or_else(|| invalid("missing cold points"))
}

fn control_fits(report: &Value, route: &str, service: u64, gbps: u64) -> Result<bool> {
    let points = shared_points(report, route, service, gbps)?;
    for point in points {
        let audit = &point["audit"];
        let observations = audit["observations"]
            .as_array()
            .ok_or_else(|| invalid("missing cold observations"))?;
        check(observations.len() == 7, "cold point lost a scenario")?;
        if audit["fits"] == true
            && observations
                .iter()
                .all(|o| o["resource"] == 0 && o["memory_fits"] == true)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(in crate::convergence) fn cold_fit(report: &Value, gbps: u64) -> Result<bool> {
    match gbps {
        50 => control_fits(report, "one-cycle", 6, 50),
        100 => control_fits(report, "two-fixed", 7, 100),
        _ => Err(invalid("unknown cold link rate")),
    }
}

#[derive(Clone, Copy)]
struct Point {
    check_ns: u64,
    write_ns: u64,
    bytes_ns: u64,
    flight_ns: u64,
}

#[derive(Clone, Copy)]
struct Case<'a> {
    g: u64,
    pending: bool,
    arm: &'a str,
    late: bool,
}

fn booked(r: &Row, check_ns: u64, write_ns: u64) -> u128 {
    u128::from(r.checks) * u128::from(check_ns) + u128::from(r.writes) * u128::from(write_ns)
}

fn pass_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.work).div_ceil(u128::from(bytes_ns))
}

fn used(r: &Row, check_ns: u64, write_ns: u64, bytes_ns: u64, flight_ns: u64, step: u64) -> u128 {
    let fixed = u128::from(r.caller)
        + u128::from(r.wire_ns)
        + 2 * u128::from(r.turns) * u128::from(flight_ns)
        + booked(r, check_ns, write_ns)
        + pass_ns(r, bytes_ns);
    u128::from(r.local) + u128::from(r.count) * (fixed + u128::from(step))
}

fn cpu(r: &Row, check_ns: u64, write_ns: u64, bytes_ns: u64) -> u128 {
    let fixed = u128::from(r.caller) + 4 * booked(r, check_ns, write_ns) + pass_ns(r, bytes_ns);
    u128::from(r.local) + u128::from(r.count) * fixed
}

fn threshold(r: &Row, check_ns: u64, write_ns: u64, bytes_ns: u64, flight_ns: u64) -> Result<i128> {
    check(r.count > 0, "zero delivery row count")?;
    let fixed = u128::from(r.caller)
        + u128::from(r.wire_ns)
        + 2 * u128::from(r.turns) * u128::from(flight_ns)
        + booked(r, check_ns, write_ns)
        + pass_ns(r, bytes_ns);
    let fixed = i128::try_from(fixed).map_err(|_| invalid("delivery row overflow"))?;
    let room = i128::from(r.budget) - i128::from(r.local);
    Ok(room.div_euclid(i128::from(r.count)) - fixed)
}

fn build_cell(case: Case, rows: &[&Row], p: Point, cold_fit: bool) -> Result<Cell> {
    check(rows.len() == 14, "lost delivery cell row")?;
    let mut cpu_fit = true;
    let mut time_fits = [true; 3];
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
                time_fits[k] = false;
            }
        }
        let th = threshold(r, p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns)?;
        if worst.is_none_or(|(min, _)| th < min) {
            worst = Some((th, idx));
        }
    }
    let (min_th, worst_idx) = worst.ok_or_else(|| invalid("empty delivery cell"))?;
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
            "delivery step boundary failed",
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
            "delivery next step also fits",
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
            "delivery zero step fits",
        )?;
        (None, 0)
    };
    let fits = [
        time_fits[0] && cpu_fit && cold_fit,
        time_fits[1] && cpu_fit && cold_fit,
        time_fits[2] && cpu_fit && cold_fit,
    ];
    Ok(Cell {
        g: case.g,
        pending: case.pending,
        arm: case.arm.into(),
        late: case.late,
        check_ns: p.check_ns,
        write_ns: p.write_ns,
        bytes_ns: p.bytes_ns,
        flight_ns: p.flight_ns,
        max_step_ns,
        next_ns,
        binding,
        cpu_fit,
        cold_fit,
        fits,
    })
}

fn joint_counts(cells: &[Cell], step: usize, pending: bool, arm: &str) -> usize {
    let mut n = 0;
    for e in cells
        .iter()
        .filter(|c| c.pending == pending && c.arm == arm && !c.late)
    {
        let found = cells.iter().any(|l| {
            l.pending == pending
                && l.arm == arm
                && l.late
                && l.g == e.g
                && l.check_ns == e.check_ns
                && l.write_ns == e.write_ns
                && l.bytes_ns == e.bytes_ns
                && l.flight_ns == e.flight_ns
                && l.fits[step]
        });
        if e.fits[step] && found {
            n += 1;
        }
    }
    n
}

pub(super) fn sweep(rows: &[Row], cold: [(&str, [bool; 2]); 2]) -> Result<(Vec<Cell>, Value)> {
    let mut groups: Vec<(u64, bool)> = vec![];
    for r in rows {
        if !groups.contains(&(r.g, r.pending)) {
            groups.push((r.g, r.pending));
        }
    }
    check(groups.len() == 4, "changed delivery group count")?;
    let group_count = groups.len() * cold.len() * 2;
    let mut cells = Vec::with_capacity(2304);
    for (g, pending) in groups {
        let g_index = match g {
            50 => 0,
            100 => 1,
            _ => return Err(invalid("unknown delivery link rate")),
        };
        for &(arm, fits) in &cold {
            let cold_fit = fits[g_index];
            for late in [false, true] {
                let selected = rows
                    .iter()
                    .filter(|r| r.g == g && r.pending == pending && r.arm == arm && r.late == late)
                    .collect::<Vec<_>>();
                check(selected.len() == 14, "lost delivery row group")?;
                let case = Case {
                    g,
                    pending,
                    arm,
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
    check(cells.len() == 2304, "lost delivery cell")?;
    let mut by_step = vec![];
    for (step_idx, step) in STEP_NS.iter().enumerate() {
        let count = |pending: bool, arm: &str| joint_counts(&cells, step_idx, pending, arm);
        let serial_push = count(false, "push");
        let serial_fetch = count(false, "fetch");
        let pending_push = count(true, "push");
        let pending_fetch = count(true, "fetch");
        by_step.push(json!({
            "step_ns": step,
            "serial": {"push": serial_push, "fetch": serial_fetch},
            "pending": {"push": pending_push, "fetch": pending_fetch},
            "arms": {"push": serial_push + pending_push, "fetch": serial_fetch + pending_fetch},
        }));
    }
    let mut cold_map = serde_json::Map::new();
    for &(arm, fits) in &cold {
        cold_map.insert(arm.to_string(), json!({"50": fits[0], "100": fits[1]}));
    }
    let summary = json!({
        "rows": rows.len(),
        "groups": group_count,
        "cells": cells.len(),
        "steps_ns": STEP_NS,
        "cold_fit": cold_map,
        "joint": {
            "requires_both_loss_schedules_same_price": true,
            "requires_all_14_rows": true,
            "requires_time_cpu_and_cold": true,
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
    });
    Ok((cells, summary))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str, count: u64, budget: u64, local: u64) -> Row {
        Row {
            g: 50,
            pending: false,
            arm: "push".into(),
            late: false,
            label: label.into(),
            count,
            checks: 2,
            writes: 3,
            bytes: 1000,
            order_bps: 1,
            wire_ns: 100,
            turns: 5,
            work: 1000,
            budget,
            caller: 0,
            local,
        }
    }

    #[test]
    fn integer_neighbour_and_zero_failure() {
        let r = row("A", 1, 10_000, 100);
        let th = threshold(&r, 100, 100, 10, 100).unwrap();
        assert_eq!(th, 8200);
        let cells_rows = [&r; 14];
        let case = Case {
            g: 50,
            pending: false,
            arm: "push",
            late: false,
        };
        let p = Point {
            check_ns: 100,
            write_ns: 100,
            bytes_ns: 10,
            flight_ns: 100,
        };
        let c = build_cell(case, &cells_rows, p, true).unwrap();
        let max = c.max_step_ns.unwrap();
        assert_eq!(max, 8200);
        assert!(used(&r, 100, 100, 10, 100, max) <= 10_000);
        assert!(used(&r, 100, 100, 10, 100, max + 1) > 10_000);
        assert_eq!(c.next_ns, max + 1);
        let zero = row("B", 1, 100, 100);
        let zeros = [&zero; 14];
        let c = build_cell(case, &zeros, p, true).unwrap();
        assert!(c.max_step_ns.is_none());
        assert_eq!(c.next_ns, 0);
    }

    #[test]
    fn count_scales_the_step_and_keeps_local_once() {
        let r = row("C", 10, 100_000, 100);
        let th = threshold(&r, 500, 500, 32, 500).unwrap();
        assert_eq!(th, 2358);
        let max = th as u64;
        assert!(used(&r, 500, 500, 32, 500, max) <= 100_000);
        assert!(used(&r, 500, 500, 32, 500, max + 1) > 100_000);
    }
}
