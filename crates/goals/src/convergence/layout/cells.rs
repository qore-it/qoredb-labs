//! Sweep the D069 grid with separately rounded layout byte work.
use super::super::{Result, check, invalid};
use super::rows::Row;
use super::summary;
use super::{ARMS, CONTEXTS, PATHS, STEP_NS};
use serde::Serialize;
use serde_json::Value;

pub(super) use crate::convergence::delivery::cold_fit;

pub(super) const CHECK_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const WRITE_NS: [u64; 3] = [500, 1000, 2000];
pub(super) const BYTES_NS: [u64; 4] = [4, 8, 16, 32];
pub(super) const FLIGHT_NS: [u64; 4] = [500, 1000, 1500, 2000];

#[derive(Serialize, Clone)]
pub(super) struct Cell {
    pub arm: &'static str,
    pub g: u64,
    pub pending: bool,
    pub path: &'static str,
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
    pub one: [bool; 3],
    pub two: [bool; 3],
}

#[derive(Clone, Copy)]
pub(super) struct Point {
    pub check_ns: u64,
    pub write_ns: u64,
    pub bytes_ns: u64,
    pub flight_ns: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Case {
    pub arm: &'static str,
    pub g: u64,
    pub pending: bool,
    pub path: &'static str,
    pub late: bool,
}

fn booked(r: &Row, check_ns: u64, write_ns: u64) -> u128 {
    let writes = u128::from(r.turns - r.checks);
    u128::from(r.checks) * u128::from(check_ns) + writes * u128::from(write_ns)
}

fn pass_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.work).div_ceil(u128::from(bytes_ns))
}

fn online_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.online).div_ceil(u128::from(bytes_ns))
}

fn extra_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.extra).div_ceil(u128::from(bytes_ns))
}

fn added_ns(r: &Row, bytes_ns: u64) -> u128 {
    u128::from(r.auth_ns) + extra_ns(r, bytes_ns)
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
        + online_ns(r, bytes_ns)
        + added_ns(r, bytes_ns);
    u128::from(r.local) + u128::from(r.count) * (fixed + u128::from(step))
}

pub(super) fn cpu(r: &Row, check_ns: u64, write_ns: u64, bytes_ns: u64) -> u128 {
    let fixed = u128::from(r.caller)
        + 4 * booked(r, check_ns, write_ns)
        + pass_ns(r, bytes_ns)
        + online_ns(r, bytes_ns)
        + added_ns(r, bytes_ns);
    u128::from(r.local) + u128::from(r.count) * fixed
}

fn threshold(r: &Row, p: Point) -> Result<i128> {
    check(r.count > 0, "zero layout row count")?;
    let fixed = u128::from(r.caller)
        + u128::from(r.wire_ns)
        + 2 * u128::from(r.turns) * u128::from(p.flight_ns)
        + booked(r, p.check_ns, p.write_ns)
        + pass_ns(r, p.bytes_ns)
        + online_ns(r, p.bytes_ns)
        + added_ns(r, p.bytes_ns);
    let fixed = i128::try_from(fixed).map_err(|_| invalid("layout row overflow"))?;
    let room = i128::from(r.budget) - i128::from(r.local);
    Ok(room.div_euclid(i128::from(r.count)) - fixed)
}

pub(super) fn build_cell(case: Case, rows: &[&Row], p: Point, cold_fit: bool) -> Result<Cell> {
    check(rows.len() == 14, "lost layout cell row")?;
    let mut cpu_fit = true;
    let mut one_time = [true; 3];
    let mut two_time = [true; 3];
    let mut worst: Option<(i128, usize)> = None;
    for (idx, r) in rows.iter().enumerate() {
        check(r.turns >= r.checks, "layout row turns below checks")?;
        check(r.budget > 0, "zero layout budget")?;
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
                .ok_or_else(|| invalid("layout force overflow"))?;
            if used(r, p.check_ns, p.write_ns, p.bytes_ns, p.flight_ns, twice)
                > u128::from(r.budget)
            {
                two_time[k] = false;
            }
        }
        let th = threshold(r, p)?;
        if worst.is_none_or(|(min, _)| th < min) {
            worst = Some((th, idx));
        }
    }
    let (min_th, worst_idx) = worst.ok_or_else(|| invalid("empty layout cell"))?;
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
            "layout step boundary failed",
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
            "layout next step also fits",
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
            "layout zero step fits",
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
        arm: case.arm,
        g: case.g,
        pending: case.pending,
        path: case.path,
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
        one,
        two,
    })
}

pub(super) fn sweep(
    rows: &[Row],
    cold: [(&'static str, [bool; 2]); 4],
) -> Result<(Vec<Cell>, Value)> {
    check(
        ARMS.iter()
            .zip(cold.iter())
            .all(|(arm, (name, _))| *arm == *name),
        "changed layout cold arms",
    )?;
    let mut groups: Vec<(u64, bool)> = vec![];
    for r in rows {
        if !groups.contains(&(r.g, r.pending)) {
            groups.push((r.g, r.pending));
        }
    }
    check(groups.len() == 4, "changed layout group count")?;
    let mut cells = Vec::with_capacity(9216);
    for (g, pending) in groups {
        let g_index = match g {
            50 => 0,
            100 => 1,
            _ => return Err(invalid("unknown layout link rate")),
        };
        for &(arm, fits) in &cold {
            let cold_fit = fits[g_index];
            for path in PATHS {
                for late in [false, true] {
                    let selected = rows
                        .iter()
                        .filter(|r| {
                            r.arm == arm
                                && r.g == g
                                && r.pending == pending
                                && r.path == path
                                && r.late == late
                        })
                        .collect::<Vec<_>>();
                    check(selected.len() == 14, "lost layout row group")?;
                    let case = Case {
                        arm,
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
    }
    check(cells.len() == 9216, "lost layout cell")?;
    let summary = summary::build(rows, &cells, &cold)?;
    Ok((cells, summary))
}
