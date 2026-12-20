pub(crate) use super::pricing_input::{
    ACTIVATION_NS, BYTES_NS, CADENCES, CHECK_NS, COLD_AUDIT, COLD_HOT, COLD_REPAIR, COLD_SEARCH,
    EMBEDDED_TRAILER, EXTRA_BYTE_BASE, FLIGHT_NS, INHERITED_VOTER_BYTES, LOCAL_NS, NATIVE_CAPS,
    OBSERVATION_NS, PRIVATE_CAPS, PRIVATE_STAGES, SUPPORT_DENOMINATOR, TERMINAL_RECEIPT_MAX,
    VOTE_NS, WARM_BODY_PAGE_MAX, WARM_MAX, WRITE_NS,
};
use super::pricing_input::{Point, Row, parse_q};
use serde_json::Value;

struct Cost {
    time_zero: i128,
    cpu_zero: i128,
    time_slope: i128,
    cpu_slope: i128,
    budget: i128,
}

impl Cost {
    fn fits(&self, local: u64) -> bool {
        let d = i128::from(local);
        self.time_zero + self.time_slope * d <= self.budget
            && self.cpu_zero + self.cpu_slope * d <= 4 * self.budget
    }
}

pub(crate) struct Limit {
    pub max: Option<u64>,
    pub fits: [bool; 4],
    pub equal_fit: bool,
    checks: usize,
}

fn ceil_div(num: i128, den: i128) -> Result<i128, String> {
    if den <= 0 || num < 0 {
        return Err("invalid positive division".into());
    }
    Ok((num + den - 1) / den)
}

fn evaluate(
    rows: &[Row],
    point: Point,
    form: &str,
    cap: u64,
    cadence: u64,
    vote: u64,
) -> Result<Limit, String> {
    if rows.len() != 14 || point.bytes_ns == 0 || cadence == 0 {
        return Err("invalid priced workload".into());
    }
    let stages = match form {
        "native" => 0,
        "private" => PRIVATE_STAGES,
        _ => return Err("unknown form".into()),
    };
    let rate = i128::from(point.bytes_ns);
    let extra_work = ceil_div(i128::from(EXTRA_BYTE_BASE) + 2 * i128::from(cap), rate)?;
    let support_ns = ceil_div(
        i128::from(COLD_HOT)
            + i128::from(COLD_AUDIT)
            + i128::from(COLD_REPAIR)
            + 2 * i128::from(COLD_SEARCH),
        rate,
    )?;
    let window_elapsed = i128::from(ACTIVATION_NS) + i128::from(OBSERVATION_NS);
    let window_cpu = 2 * window_elapsed;
    let mut costs = Vec::with_capacity(rows.len());
    for row in rows {
        if row.count == 0 || row.budget == 0 || row.turns < row.checks {
            return Err("invalid row prices".into());
        }
        let count = i128::from(row.count);
        let booked = i128::from(row.checks) * i128::from(point.check_ns)
            + i128::from(row.turns - row.checks) * i128::from(point.write_ns);
        let pass = ceil_div(i128::from(row.work), rate)?;
        let online = ceil_div(i128::from(row.online), rate)?;
        let layout_extra = ceil_div(i128::from(row.extra), rate)?;
        let added = i128::from(row.auth_ns) + layout_extra;
        let elapsed_fixed = i128::from(row.caller)
            + i128::from(row.wire_ns)
            + 2 * i128::from(row.turns) * i128::from(point.flight_ns)
            + booked
            + pass
            + online
            + added;
        let cpu_fixed = i128::from(row.caller) + 4 * booked + pass + online + added;
        let support_cpu = ceil_div(support_ns * i128::from(row.budget), SUPPORT_DENOMINATOR)?;
        let time_zero = i128::from(row.local)
            + count * (elapsed_fixed + extra_work + window_elapsed + i128::from(vote));
        let cpu_zero =
            i128::from(row.local) + count * (cpu_fixed + extra_work + window_cpu) + support_cpu;
        let blocks = ceil_div(count, i128::from(cadence))?;
        let time_slope = blocks + stages * count;
        let cpu_slope = 2 * blocks + 2 * stages * count;
        if time_slope <= 0 || cpu_slope <= 0 {
            return Err("invalid price slope".into());
        }
        costs.push(Cost {
            time_zero,
            cpu_zero,
            time_slope,
            cpu_slope,
            budget: i128::from(row.budget),
        });
    }
    let mut bound: Option<i128> = None;
    for c in &costs {
        let tb = (c.budget - c.time_zero).div_euclid(c.time_slope);
        let cb = (4 * c.budget - c.cpu_zero).div_euclid(c.cpu_slope);
        let entry = tb.min(cb);
        bound = Some(bound.map_or(entry, |old| old.min(entry)));
    }
    let min_bound = bound.ok_or("empty priced workload")?;
    let max_local = u64::try_from(min_bound).ok();
    let all = |d: u64| costs.iter().all(|c| c.fits(d));
    if all(0) != max_local.is_some() {
        return Err("priced zero boundary disagrees".into());
    }
    let mut checks = 2usize;
    if let Some(last) = max_local {
        if !all(last) {
            return Err("priced last fit failed substitution".into());
        }
        let next = last.checked_add(1).ok_or("priced boundary overflow")?;
        if all(next) {
            return Err("priced first failing neighbour fits".into());
        }
        checks += 2;
    } else if all(0) {
        return Err("priced zero boundary fits".into());
    } else {
        checks += 1;
    }
    let mut fits = [false; 4];
    for (i, &local) in LOCAL_NS.iter().enumerate() {
        let pass = all(local);
        if pass != max_local.is_some_and(|last| last >= local) {
            return Err("priced local menu disagrees with threshold".into());
        }
        fits[i] = pass;
        checks += 1;
    }
    let equal_pass = all(vote);
    if equal_pass != max_local.is_some_and(|last| last >= vote) {
        return Err("priced equal service disagrees with threshold".into());
    }
    checks += 1;
    Ok(Limit {
        max: max_local,
        fits,
        equal_fit: equal_pass,
        checks,
    })
}

#[derive(Clone, Copy, Default)]
struct Stats {
    thresholds: usize,
    last_fit_checked: usize,
    first_failing_checked: usize,
    zero_checked: usize,
    zero_fit_count: usize,
    menu_checks: usize,
    equal_checks: usize,
    min_last: Option<u64>,
    max_last: Option<u64>,
}

impl Stats {
    fn record(&mut self, limit: &Limit) {
        self.thresholds += 1;
        self.zero_checked += 1;
        self.menu_checks += 4;
        self.equal_checks += 1;
        if let Some(last) = limit.max {
            self.last_fit_checked += 1;
            self.first_failing_checked += 1;
            self.zero_fit_count += 1;
            self.min_last = Some(self.min_last.map_or(last, |old| old.min(last)));
            self.max_last = Some(self.max_last.map_or(last, |old| old.max(last)));
        }
    }
    fn merge(&mut self, other: &Self) {
        self.thresholds += other.thresholds;
        self.last_fit_checked += other.last_fit_checked;
        self.first_failing_checked += other.first_failing_checked;
        self.zero_checked += other.zero_checked;
        self.zero_fit_count += other.zero_fit_count;
        self.menu_checks += other.menu_checks;
        self.equal_checks += other.equal_checks;
        if let Some(value) = other.min_last {
            self.min_last = Some(self.min_last.map_or(value, |old| old.min(value)));
        }
        if let Some(value) = other.max_last {
            self.max_last = Some(self.max_last.map_or(value, |old| old.max(value)));
        }
    }
}

#[derive(Clone)]
pub(crate) struct Group {
    pub form: &'static str,
    pub cap: u64,
    pub cadence: u64,
    pub g: u64,
    pub pending: bool,
    pub best_local_ns: Vec<Option<u64>>,
    pub joint: Vec<Vec<u64>>,
    pub equal_price_counts: Vec<u64>,
}

#[derive(Clone, Copy)]
pub(crate) struct BoundaryForm {
    pub form: &'static str,
    pub groups: usize,
    pub paired_prices: usize,
    pub priced_losses: usize,
    pub thresholds: usize,
    pub last_fit_checked: usize,
    pub first_failing_checked: usize,
    pub zero_checked: usize,
    pub zero_fit_count: usize,
    pub menu_checks: usize,
    pub equal_checks: usize,
    pub min_last_fit_ns: Option<u64>,
    pub max_last_fit_ns: Option<u64>,
}

pub(crate) struct Boundaries {
    pub paired_prices: usize,
    pub priced_losses: usize,
    pub vote_thresholds: usize,
    pub last_fit_checked: usize,
    pub first_failing_neighbor_checked: usize,
    pub zero_checked: usize,
    pub zero_fit_count: usize,
    pub menu_checks: usize,
    pub equal_checks: usize,
    pub min_last_fit_ns: Option<u64>,
    pub max_last_fit_ns: Option<u64>,
    pub by_form: [BoundaryForm; 2],
}

pub(crate) struct Expected {
    pub groups: Vec<Group>,
    pub boundaries: Boundaries,
    pub admitted: bool,
    pub admitted_groups: usize,
    pub base_rows: usize,
    pub base_cells: usize,
    pub arithmetic_checks: usize,
    pub thresholds: usize,
}

pub(crate) fn build(q: &Value) -> Result<Expected, String> {
    let parsed = parse_q(q)?;
    let mut groups = Vec::with_capacity(60);
    let mut stats = [Stats::default(); 2];
    let mut form_groups = [0usize; 2];
    let mut form_paired = [0usize; 2];
    let mut admitted = false;
    let mut admitted_groups = 0usize;
    let mut arithmetic_checks = 0usize;
    for (fi, form) in ["native", "private"].into_iter().enumerate() {
        let caps: &[u64] = if form == "native" {
            &NATIVE_CAPS
        } else {
            &PRIVATE_CAPS
        };
        for &cap in caps {
            for &cadence in &CADENCES {
                for g in [50u64, 100] {
                    for pending in [false, true] {
                        let early_rows = parsed
                            .rows
                            .get(&(g, pending, false))
                            .ok_or("missing D069 early rows")?;
                        let late_rows = parsed
                            .rows
                            .get(&(g, pending, true))
                            .ok_or("missing D069 late rows")?;
                        let points = parsed
                            .points
                            .get(&(g, pending, false))
                            .ok_or("missing D069 grid")?;
                        let mut best: [Option<u64>; 3] = [None; 3];
                        let mut joint = [[0u64; 4]; 3];
                        let mut equal = [0u64; 3];
                        let mut paired = 0usize;
                        for point in points {
                            for (vi, &vote) in VOTE_NS.iter().enumerate() {
                                let early = evaluate(early_rows, *point, form, cap, cadence, vote)?;
                                let late = evaluate(late_rows, *point, form, cap, cadence, vote)?;
                                arithmetic_checks += early.checks + late.checks;
                                stats[fi].record(&early);
                                stats[fi].record(&late);
                                if let (Some(a), Some(b)) = (early.max, late.max) {
                                    let common = a.min(b);
                                    best[vi] = Some(best[vi].map_or(common, |old| old.max(common)));
                                }
                                if early.equal_fit && late.equal_fit {
                                    equal[vi] += 1;
                                }
                                for di in 0..4 {
                                    if early.fits[di] && late.fits[di] {
                                        joint[vi][di] += 1;
                                    }
                                }
                            }
                            paired += 1;
                        }
                        if paired != 144 {
                            return Err("unbalanced D071 price group".into());
                        }
                        form_groups[fi] += 1;
                        form_paired[fi] += paired;
                        if form == "native"
                            && cap == 2048
                            && cadence == 3
                            && !pending
                            && (joint[0][2] > 0 || joint[0][3] > 0)
                        {
                            admitted = true;
                            admitted_groups += 1;
                        }
                        groups.push(Group {
                            form,
                            cap,
                            cadence,
                            g,
                            pending,
                            best_local_ns: best.to_vec(),
                            joint: joint.iter().map(|row| row.to_vec()).collect(),
                            equal_price_counts: equal.to_vec(),
                        });
                    }
                }
            }
        }
    }
    let mut total = Stats::default();
    for s in &stats {
        total.merge(s);
    }
    let total_paired = form_paired[0] + form_paired[1];
    if groups.len() != 60
        || form_groups != [48, 12]
        || total_paired != 8_640
        || total.thresholds != 51_840
        || total.menu_checks != 207_360
        || total.equal_checks != 51_840
        || total.zero_checked != 51_840
    {
        return Err("changed D071 threshold cardinality".into());
    }
    let by_form = std::array::from_fn(|i| BoundaryForm {
        form: if i == 0 { "native" } else { "private" },
        groups: form_groups[i],
        paired_prices: form_paired[i],
        priced_losses: form_paired[i] * 2,
        thresholds: stats[i].thresholds,
        last_fit_checked: stats[i].last_fit_checked,
        first_failing_checked: stats[i].first_failing_checked,
        zero_checked: stats[i].zero_checked,
        zero_fit_count: stats[i].zero_fit_count,
        menu_checks: stats[i].menu_checks,
        equal_checks: stats[i].equal_checks,
        min_last_fit_ns: stats[i].min_last,
        max_last_fit_ns: stats[i].max_last,
    });
    let boundaries = Boundaries {
        paired_prices: total_paired,
        priced_losses: total_paired * 2,
        vote_thresholds: total.thresholds,
        last_fit_checked: total.last_fit_checked,
        first_failing_neighbor_checked: total.first_failing_checked,
        zero_checked: total.zero_checked,
        zero_fit_count: total.zero_fit_count,
        menu_checks: total.menu_checks,
        equal_checks: total.equal_checks,
        min_last_fit_ns: total.min_last,
        max_last_fit_ns: total.max_last,
        by_form,
    };
    Ok(Expected {
        groups,
        boundaries,
        admitted,
        admitted_groups,
        base_rows: parsed.base_rows,
        base_cells: parsed.base_cells,
        arithmetic_checks,
        thresholds: total.thresholds,
    })
}
