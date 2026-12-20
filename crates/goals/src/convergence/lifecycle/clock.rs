use super::*;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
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

#[derive(Clone, Copy, Deserialize, Serialize)]
struct Price {
    g: u64,
    late: bool,
    pending: bool,
    check_ns: u64,
    write_ns: u64,
    flight_ns: u64,
    bytes_ns: u64,
}

#[derive(Serialize)]
struct Limit {
    vote_ns: u64,
    max_local_ns: Option<u64>,
    next_ns: u64,
    binding: String,
    cpu_binding: bool,
    fits: [bool; 4],
    equal_fit: bool,
}

#[derive(Serialize)]
pub(super) struct Cell {
    price: Price,
    projection: u64,
    cold_fit: bool,
    extra_ns: u64,
    support_cpu_ns_s: u64,
    limits: Vec<Limit>,
}

struct Demand<'a> {
    label: &'a str,
    count: i128,
    time: i128,
    cpu: i128,
}

impl Demand<'_> {
    fn left(&self, vote: u64) -> (i128, i128) {
        (
            self.time.div_euclid(self.count) - i128::from(vote),
            self.cpu.div_euclid(self.count),
        )
    }

    fn fits(&self, vote: u64, d: u64) -> bool {
        self.time >= self.count * i128::from(vote + 3 * d)
            && self.cpu >= self.count * i128::from(6 * d)
    }
}

fn ceiling(rows: &[Demand<'_>], vote: u64, funded: bool) -> Result<Limit> {
    let (bound, row, cpu) = rows
        .iter()
        .map(|r| {
            let (time, cpu) = r.left(vote);
            let (t, c) = (time.div_euclid(3), cpu.div_euclid(6));
            (t.min(c), r, c < t)
        })
        .min_by_key(|x| x.0)
        .ok_or_else(|| invalid("empty lifecycle price"))?;
    let max = u64::try_from(bound).ok();
    let next = max.map_or(0, |d| d + 1);
    let pass = |d| rows.iter().all(|r| r.fits(vote, d));
    check(
        max.is_none_or(pass) && !row.fits(vote, next),
        "incorrect local durability threshold",
    )?;
    Ok(Limit {
        vote_ns: vote,
        max_local_ns: max,
        next_ns: next,
        binding: row.label.into(),
        cpu_binding: cpu,
        fits: LOCAL.map(|d| funded && pass(d)),
        equal_fit: funded && pass(vote),
    })
}

fn cell(rows: &[Row], p: Price, calendar: &Value) -> Result<Cell> {
    let projection = n(calendar, "projection")?;
    let rate = p.bytes_ns;
    let extra_ns = (LEDGER + 2 * projection + 2 * RECEIPT).div_ceil(rate);
    let support = (n(calendar, "hot")?
        + n(calendar, "audit")?
        + n(calendar, "repair")?
        + 2 * n(calendar, "search")?)
    .div_ceil(rate);
    let link = calendar["links"]
        .as_array()
        .and_then(|ls| ls.iter().find(|l| l["g"] == p.g))
        .ok_or_else(|| invalid("lost lifecycle link"))?;
    let cold_fit = link["fits"]
        .as_bool()
        .ok_or_else(|| invalid("missing cold verdict"))?;
    let mut demands = vec![];
    for r in rows
        .iter()
        .filter(|r| (r.g, r.pending, r.late) == (p.g, p.pending, p.late))
    {
        check(
            r.count > 0 && r.turns == r.checks + 3,
            "unexpected Base workload",
        )?;
        let work = r.work.div_ceil(rate)
            + r.online.div_ceil(rate)
            + r.extra.div_ceil(rate)
            + r.caller
            + extra_ns;
        let booked = r.checks * p.check_ns + 3 * p.write_ns;
        let time =
            r.local + r.count * (work + booked + r.wire_ns + 2 * p.flight_ns * r.turns + OBSERVER);
        let cpu = r.local
            + r.count * (work + 4 * booked + 2 * OBSERVER)
            + (support * r.budget).div_ceil(800_000_000);
        demands.push(Demand {
            label: &r.label,
            count: r.count.into(),
            time: i128::from(r.budget) - i128::from(time),
            cpu: 4 * i128::from(r.budget) - i128::from(cpu),
        });
    }
    check(demands.len() == 14, "missing lifecycle workload")?;
    let limits = layout::STEP_NS
        .map(|v| ceiling(&demands, v, cold_fit))
        .into_iter()
        .collect::<Result<_>>()?;
    Ok(Cell {
        price: p,
        projection,
        cold_fit,
        extra_ns,
        support_cpu_ns_s: support,
        limits,
    })
}

fn summary(cells: &[Cell]) -> Result<Value> {
    let mut groups = vec![];
    let mut admitted = false;
    for projection in PROJECTIONS {
        for g in [50, 100] {
            for pending in [false, true] {
                let mut seen = 0;
                let mut best = [None; 3];
                let mut equal = [0; 3];
                let mut counts = [[0; 4]; 3];
                for e in cells.iter().filter(|x| {
                    x.projection == projection
                        && x.price.g == g
                        && x.price.pending == pending
                        && !x.price.late
                }) {
                    let p = e.price;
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
                        .ok_or_else(|| invalid("no matching late loss"))?;
                    seen += 1;
                    for k in 0..3 {
                        let (early, last) = (&e.limits[k], &late.limits[k]);
                        best[k] = best[k].max(early.max_local_ns.min(last.max_local_ns));
                        equal[k] += usize::from(early.equal_fit && last.equal_fit);
                        for j in 0..4 {
                            if early.fits[j] && last.fits[j] {
                                counts[k][j] += 1;
                                admitted |= !pending;
                            }
                        }
                    }
                }
                check(seen == 144, "unbalanced lifecycle prices")?;
                groups.push(
                    json!({"projection":projection,"g":g,"pending":pending,"paired":seen,
                    "best_clock_ns":best,"joint":counts,"equal_price_counts":equal}),
                );
            }
        }
    }
    Ok(
        json!({"cells":cells.len(),"vote_ns":layout::STEP_NS,"local_ns":LOCAL,"groups":groups,
        "scalar_admitted":admitted,"combined_positions":8,"second_full_over_pending":false}),
    )
}

pub(super) fn price(prior: &Value, cold: &[Value]) -> Result<(Vec<Cell>, Value)> {
    let base = |v: &&Value| v["arm"] == "base" && v["path"] == "view";
    let rows = prior["rows"]
        .as_array()
        .ok_or_else(|| invalid("missing Base rows"))?
        .iter()
        .filter(base)
        .map(|v| serde_json::from_value(v.clone()))
        .collect::<std::result::Result<Vec<Row>, _>>()?;
    let mut cells = Vec::new();
    for value in prior["cells"]
        .as_array()
        .ok_or_else(|| invalid("missing Base grid"))?
        .iter()
        .filter(base)
    {
        let point: Price = serde_json::from_value(value.clone())?;
        for calendar in cold {
            cells.push(cell(&rows, point, calendar)?);
        }
    }
    check(
        rows.len() == 112 && cells.len() == 2304,
        "incomplete lifecycle grid",
    )?;
    let summary = summary(&cells)?;
    Ok((cells, summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_stage_must_fit_at_the_same_price() {
        let mut rows = [
            Demand {
                label: "time",
                time: 38,
                count: 2,
                cpu: 120,
            },
            Demand {
                label: "cpu",
                time: 100,
                count: 1,
                cpu: 23,
            },
        ];
        let l = ceiling(&rows, 4, true).unwrap();
        assert_eq!(
            (l.max_local_ns, l.next_ns, l.cpu_binding),
            (Some(3), 4, true)
        );
        rows[1].cpu = 60;
        assert_eq!(ceiling(&rows, 4, true).unwrap().max_local_ns, Some(5));
        assert_eq!(ceiling(&rows, 20, true).unwrap().max_local_ns, None);
        assert!(!ceiling(&rows, 4, false).unwrap().equal_fit);
    }
}
