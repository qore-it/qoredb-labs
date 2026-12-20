pub(crate) use super::spec::*;
use serde_json::{Value, json};

struct Row {
    label: String,
    g: u64,
    late: bool,
    pending: bool,
    budget: u64,
    count: u64,
    checks: u64,
    turns: u64,
    wire_ns: u64,
    caller: u64,
    local: u64,
    work: u64,
    online: u64,
    extra: u64,
}

#[derive(Clone)]
pub struct Price {
    pub g: u64,
    pub late: bool,
    pub pending: bool,
    pub check_ns: u64,
    pub write_ns: u64,
    pub flight_ns: u64,
    pub bytes_ns: u64,
}

struct Demand {
    label: String,
    count: i128,
    time: i128,
    cpu: i128,
}

impl Demand {
    fn fits(&self, vote: u64, d: u64) -> bool {
        self.time >= self.count * (i128::from(vote) + 3 * i128::from(d))
            && self.cpu >= self.count * 6 * i128::from(d)
    }
}

pub struct Limit {
    pub vote_ns: u64,
    pub max_local_ns: Option<u64>,
    pub next_ns: u64,
    pub binding: String,
    pub cpu_binding: bool,
    pub fits: [bool; 4],
    pub equal_fit: bool,
}

pub struct Cell {
    pub price: Price,
    pub projection: u64,
    pub cold_fit: bool,
    pub extra_ns: u64,
    pub support_cpu_ns_s: u64,
    pub limits: Vec<Limit>,
}

pub struct Calendar {
    pub projection: u64,
    pub kind: &'static str,
    pub rates: Rates,
    pub no_retirement: Value,
    pub link_fits: Vec<(u64, bool)>,
    pub prices_sha: String,
    pub upstream_plan_sha: String,
}

pub struct Group {
    pub projection: u64,
    pub g: u64,
    pub pending: bool,
    pub paired: u64,
    pub best_clock_ns: [Option<u64>; 3],
    pub joint: [[u64; 4]; 3],
    pub equal_price_counts: [u64; 3],
}

pub struct Summary {
    pub groups: Vec<Group>,
    pub scalar_admitted: bool,
}

pub struct Expected {
    pub plan_sha: String,
    pub layout_space_sha: String,
    pub layout_receipt_sha: String,
    pub calibration: Calibration,
    pub cold: Vec<Calendar>,
    pub cells: Vec<Cell>,
    pub summary: Summary,
}

fn expected_cell(rows: &[&Row], p: &Price, cal: &Calendar) -> Result<Cell, String> {
    let rate = u128::from(p.bytes_ns);
    if rate == 0 {
        return Err("zero byte rate".into());
    }
    let extra_ns = checked(
        dn(
            u128::from(LEDGER) + 2 * u128::from(cal.projection) + 2 * u128::from(RECEIPT),
            rate,
        ),
        "extra_ns",
    )?;
    let support = checked(
        dn(
            u128::from(cal.rates.hot)
                + u128::from(cal.rates.audit)
                + u128::from(cal.rates.repair)
                + 2 * u128::from(cal.rates.search),
            rate,
        ),
        "support",
    )?;
    let cold_fit = cal
        .link_fits
        .iter()
        .find(|(g, _)| *g == p.g)
        .map(|(_, fit)| *fit)
        .ok_or_else(|| "missing cold link".to_string())?;
    let mut demands = Vec::with_capacity(rows.len());
    for r in rows {
        if r.count == 0 || r.turns != r.checks + 3 {
            return Err("unexpected Base workload".into());
        }
        let work = dn(u128::from(r.work), rate)
            + dn(u128::from(r.online), rate)
            + dn(u128::from(r.extra), rate)
            + u128::from(r.caller)
            + u128::from(extra_ns);
        let booked = u128::from(r.checks) * u128::from(p.check_ns)
            + u128::from(r.turns - r.checks) * u128::from(p.write_ns);
        let time = u128::from(r.local)
            + u128::from(r.count)
                * (work
                    + booked
                    + u128::from(r.wire_ns)
                    + 2 * u128::from(p.flight_ns) * u128::from(r.turns)
                    + u128::from(OBSERVER));
        let cpu = u128::from(r.local)
            + u128::from(r.count) * (work + 4 * booked + 2 * u128::from(OBSERVER))
            + dn(u128::from(support) * u128::from(r.budget), 800_000_000);
        let count = i128::from(r.count);
        let budget = i128::from(r.budget);
        let time = budget - i128::try_from(time).map_err(|_| "time")?;
        let cpu = 4 * budget - i128::try_from(cpu).map_err(|_| "cpu")?;
        demands.push(Demand {
            label: r.label.clone(),
            count,
            time,
            cpu,
        });
    }
    if demands.len() != 14 {
        return Err("missing lifecycle workload".into());
    }
    let mut limits = Vec::with_capacity(VOTE.len());
    for vote in VOTE {
        let mut chosen: Option<(i128, usize, bool)> = None;
        for (idx, d) in demands.iter().enumerate() {
            let left_time = d.time.div_euclid(d.count) - i128::from(vote);
            let left_cpu = d.cpu.div_euclid(d.count);
            let t = left_time.div_euclid(3);
            let c = left_cpu.div_euclid(6);
            let bound = t.min(c);
            let cpu_binding = c < t;
            if chosen.is_none_or(|(old, _, _)| bound < old) {
                chosen = Some((bound, idx, cpu_binding));
            }
        }
        let (bound, idx, cpu_binding) = chosen.ok_or("empty lifecycle price")?;
        let max_local_ns = u64::try_from(bound).ok();
        let next_ns = max_local_ns.map_or(0, |d| d + 1);
        let pass = |d: u64| demands.iter().all(|r| r.fits(vote, d));
        let boundary_ok = match max_local_ns {
            Some(m) => pass(m) && !pass(m + 1),
            None => !pass(0),
        };
        if !boundary_ok {
            return Err("incorrect local durability threshold".into());
        }
        limits.push(Limit {
            vote_ns: vote,
            max_local_ns,
            next_ns,
            binding: demands[idx].label.clone(),
            cpu_binding,
            fits: LOCAL.map(|d| cold_fit && pass(d)),
            equal_fit: cold_fit && pass(vote),
        });
    }
    Ok(Cell {
        price: p.clone(),
        projection: cal.projection,
        cold_fit,
        extra_ns,
        support_cpu_ns_s: support,
        limits,
    })
}

fn link_fits(cold: &Value) -> Result<Vec<Vec<(u64, bool)>>, String> {
    let entries = cold.as_array().ok_or("cold is not an array")?;
    if entries.len() != PROJECTIONS.len() {
        return Err("wrong cold calendar count".into());
    }
    let mut out = Vec::new();
    for projection in PROJECTIONS {
        let entry = entries
            .iter()
            .find(|c| c["projection"] == json!(projection))
            .ok_or_else(|| format!("missing cold projection {projection}"))?;
        let links = arr(entry, "links")?;
        let mut fits = Vec::new();
        for g in [50u64, 100] {
            let link = links
                .iter()
                .find(|l| l["g"] == json!(g))
                .ok_or_else(|| format!("missing cold link {g}"))?;
            fits.push((g, b(link, "fits")?));
        }
        out.push(fits);
    }
    Ok(out)
}

fn summary(cells: &[Cell]) -> Result<Summary, String> {
    let mut groups = Vec::new();
    let mut admitted = false;
    for projection in PROJECTIONS {
        for g in [50u64, 100] {
            for pending in [false, true] {
                let mut seen = 0u64;
                let mut best: [Option<u64>; 3] = [None; 3];
                let mut equal = [0u64; 3];
                let mut joint = [[0u64; 4]; 3];
                for e in cells.iter().filter(|x| {
                    x.projection == projection
                        && x.price.g == g
                        && x.price.pending == pending
                        && !x.price.late
                }) {
                    let p = &e.price;
                    let late = cells
                        .iter()
                        .find(|x| {
                            x.projection == projection
                                && x.price.late
                                && x.price.g == g
                                && x.price.pending == pending
                                && x.price.check_ns == p.check_ns
                                && x.price.write_ns == p.write_ns
                                && x.price.bytes_ns == p.bytes_ns
                                && x.price.flight_ns == p.flight_ns
                        })
                        .ok_or("no matching late loss")?;
                    seen += 1;
                    for k in 0..3 {
                        if let (Some(a), Some(l)) =
                            (e.limits[k].max_local_ns, late.limits[k].max_local_ns)
                        {
                            let candidate = a.min(l);
                            best[k] = match best[k] {
                                Some(old) => Some(old.max(candidate)),
                                None => Some(candidate),
                            };
                        }
                        equal[k] += u64::from(e.limits[k].equal_fit && late.limits[k].equal_fit);
                        for j in 0..4 {
                            if e.limits[k].fits[j] && late.limits[k].fits[j] {
                                joint[k][j] += 1;
                                if !pending {
                                    admitted = true;
                                }
                            }
                        }
                    }
                }
                if seen != 144 {
                    return Err("unbalanced lifecycle prices".into());
                }
                groups.push(Group {
                    projection,
                    g,
                    pending,
                    paired: seen,
                    best_clock_ns: best,
                    joint,
                    equal_price_counts: equal,
                });
            }
        }
    }
    Ok(Summary {
        groups,
        scalar_admitted: admitted,
    })
}

impl Expected {
    pub fn build(
        plan: &Value,
        plan_sha: &str,
        pins: &Pins<'_>,
        prior: &Value,
        layout_receipt: &Value,
        report_cold: &Value,
    ) -> Result<Self, String> {
        let expected = json!({
            "schema":"qoredb-goals/lifecycle-plan/v1",
            "width":8,"windows":3,"repetitions":4,"contexts":4,
            "ledger_bytes":LEDGER,"projection_bytes":PROJECTIONS,
            "receipt_bytes":RECEIPT,"observer_ns":OBSERVER,
            "additional_stages":3,"local_ns":LOCAL,"order_bps":ORDER_BPS,
            "decision_rate":DECISION_RATE,"extra_memory":16_777_216,
            "qualification_evidence":false,
        });
        for k in [
            "schema",
            "width",
            "windows",
            "repetitions",
            "contexts",
            "ledger_bytes",
            "projection_bytes",
            "receipt_bytes",
            "observer_ns",
            "additional_stages",
            "local_ns",
            "order_bps",
            "decision_rate",
            "extra_memory",
            "qualification_evidence",
        ] {
            if plan.get(k) != expected.get(k) {
                return Err(format!("changed lifecycle plan field {k}"));
            }
        }
        if s(plan, "prices_sha256")? != pins.prices_sha
            || s(plan, "upstream_sha256")? != pins.upstream_sha
            || s(plan, "owner_receipt_sha256")? != pins.owner_receipt_sha
            || s(plan, "layout_receipt_sha256")? != pins.layout_receipt_sha
            || s(plan, "layout_space_sha256")? != pins.layout_space_sha
        {
            return Err("changed lifecycle plan pins".into());
        }
        let calibration = calibration(layout_receipt, pins)?;
        let fits = link_fits(report_cold)?;
        let mut cold = Vec::new();
        for (i, projection) in PROJECTIONS.into_iter().enumerate() {
            let rates = Rates::derive(projection)?;
            let no_retirement = rates.no_retirement()?;
            cold.push(Calendar {
                projection,
                kind: if projection == PROJECTIONS[0] {
                    "full"
                } else {
                    "frontier"
                },
                rates,
                no_retirement,
                link_fits: fits[i].clone(),
                prices_sha: pins.prices_sha.into(),
                upstream_plan_sha: pins.upstream_plan_sha.into(),
            });
        }
        let mut rows = Vec::new();
        for row in arr(prior, "rows")? {
            if row["arm"] == "base" && row["path"] == "view" {
                rows.push(Row {
                    label: s(row, "label")?,
                    g: u(row, "g")?,
                    late: b(row, "late")?,
                    pending: b(row, "pending")?,
                    budget: u(row, "budget")?,
                    count: u(row, "count")?,
                    checks: u(row, "checks")?,
                    turns: u(row, "turns")?,
                    wire_ns: u(row, "wire_ns")?,
                    caller: u(row, "caller")?,
                    local: u(row, "local")?,
                    work: u(row, "work")?,
                    online: u(row, "online")?,
                    extra: u(row, "extra")?,
                });
            }
        }
        if rows.len() != 112 {
            return Err("incomplete Base View rows".into());
        }
        let mut points = Vec::new();
        for c in arr(prior, "cells")? {
            if c["arm"] == "base" && c["path"] == "view" {
                points.push(Price {
                    g: u(c, "g")?,
                    late: b(c, "late")?,
                    pending: b(c, "pending")?,
                    check_ns: u(c, "check_ns")?,
                    write_ns: u(c, "write_ns")?,
                    flight_ns: u(c, "flight_ns")?,
                    bytes_ns: u(c, "bytes_ns")?,
                });
            }
        }
        if points.len() != 1152 {
            return Err("incomplete Base View grid".into());
        }
        let mut cells = Vec::with_capacity(2304);
        for point in &points {
            for cal in &cold {
                let selected: Vec<&Row> = rows
                    .iter()
                    .filter(|r| (r.g, r.pending, r.late) == (point.g, point.pending, point.late))
                    .collect();
                cells.push(expected_cell(&selected, point, cal)?);
            }
        }
        if cells.len() != 2304 {
            return Err("incomplete lifecycle grid".into());
        }
        let summary = summary(&cells)?;
        Ok(Self {
            plan_sha: plan_sha.into(),
            layout_space_sha: pins.layout_space_sha.into(),
            layout_receipt_sha: pins.layout_receipt_sha.into(),
            calibration,
            cold,
            cells,
            summary,
        })
    }
}
