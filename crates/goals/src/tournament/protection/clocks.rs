use super::{capacity::Stock, *};

pub(super) struct Row {
    label: String,
    pending: bool,
    late: bool,
    budget: u64,
    n: u64,
    common: u64,
    cpu: u64,
}

pub(super) fn inputs(prices: &Value) -> Result<[Vec<Row>; 2]> {
    let get = |seal: usize| -> Result<Vec<Row>> {
        let entry = &prices["ceilings"][seal];
        let cells = entry["rows"]
            .as_array()
            .ok_or_else(|| GoalError::Invalid("missing D076 rows".into()))?;
        ensure(
            cells.len() == 56
                && entry["seal"] == seal
                && entry["limit_ns"] == [18_894, 17_817][seal],
            "changed D076 control",
        )?;
        cells
            .iter()
            .map(|x| {
                let n = num(x, "count")?;
                let prior = (n + n.div_ceil(3)) * 1_000;
                ensure(
                    num(x, "link")? == 100
                        && n > 0
                        && n <= RATE
                        && x["late"].is_boolean()
                        && x["pending"].is_boolean()
                        && num(x, "non_device_ns")? >= prior
                        && num(x, "cpu_ns")? >= 2 * prior,
                    "invalid prior clock",
                )?;
                Ok(Row {
                    label: x["label"]
                        .as_str()
                        .ok_or_else(|| GoalError::Invalid("missing window".into()))?
                        .into(),
                    pending: x["pending"] == true,
                    late: x["late"] == true,
                    n,
                    budget: num(x, "budget_ns")?,
                    common: num(x, "non_device_ns")? - prior,
                    cpu: num(x, "cpu_ns")? - 2 * prior,
                })
            })
            .collect()
    };
    Ok([get(0)?, get(1)?])
}

#[derive(Clone, Copy)]
struct Tuple {
    path: Path,
    seal: usize,
    rate: Option<u64>,
    link: u64,
    load: Load,
}

#[derive(Serialize)]
struct Meter {
    elapsed: u64,
    cpu: u64,
    service: [u64; 3],
    submitted: [u64; 3],
    extra_flight_ns: u64,
}

impl Meter {
    fn ok(&self, r: &Row) -> bool {
        self.elapsed <= r.budget && self.cpu <= 4 * r.budget
    }
}

fn vote_size(label: &str) -> u64 {
    if label.starts_with("steady:") || matches!(label, "Guarded:1" | "Guarded:2") {
        24_576
    } else {
        28_672
    }
}

impl Tuple {
    fn run(self, r: &Row, t: u64) -> Meter {
        self.charge(r, |submitted| {
            submitted.map(|bytes| t + self.rate.map_or(0, |rate| bytes.div_ceil(rate)))
        })
    }
    fn charge(self, r: &Row, price: impl FnOnce([u64; 3]) -> [u64; 3]) -> Meter {
        let queued = self.path != Path::Append;
        let remote = self.path == Path::Detached;
        let extra = TAG * u64::from(queued);
        let n = r.n;
        let c = n.div_ceil(3);
        let mut submitted = [HANDOFF + extra, vote_size(&r.label) + extra, CLOSE];
        if remote {
            submitted[1] *= 3;
            submitted[2] *= 2;
        }
        let service = price(submitted);
        let mut elapsed =
            r.common + n * (service[0] + service[1].max(800 * self.seal as u64)) + c * service[2];
        let mut cpu = r.cpu + 2 * (n * service[0] + c * service[2]);
        let mut extra_flight_ns = 0;
        if queued {
            let stamp = 8 * TAG / 32;
            elapsed += n * (1_000 + stamp);
            cpu += n * (4_000 + stamp);
            let support = (self.load.pool + self.load.wire).div_ceil(32);
            cpu += (support * r.budget).div_ceil(BUDGET);
        }
        if remote {
            for (bytes, count) in submitted.into_iter().zip([n, n, c]) {
                extra_flight_ns += count * (1_500 + (24 * bytes).div_ceil(self.link));
                cpu += count * 2_000;
            }
            elapsed += extra_flight_ns;
        }
        Meter {
            elapsed,
            cpu,
            service,
            submitted,
            extra_flight_ns,
        }
    }
}

fn max_start(f: impl Fn(u64) -> bool) -> Result<Option<u64>> {
    if !f(0) {
        return Ok(None);
    }
    let (mut lo, mut hi) = (0, 1_000_000);
    ensure(!f(hi), "unbounded device price")?;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if f(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    ensure(f(lo) && !f(lo + 1), "nonmaximal service price")?;
    Ok(Some(lo))
}

fn min_limit(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    Some(a?.min(b?))
}

fn point(rows: &[Row], stock: &Stock, p: Tuple) -> Result<Value> {
    let device = stock.device();
    let transfer = p.rate.map_or(0, |rate| {
        if stock.path == Path::Append {
            RATE * (HANDOFF.div_ceil(rate) + 28_672u64.div_ceil(rate))
                + RATE.div_ceil(3) * CLOSE.div_ceil(rate)
        } else {
            (stock.path.endpoint() * RATE + device.background_starts) * SLOT.div_ceil(rate)
        }
    });
    let pooled = p.rate.map_or(0, |r| device.volume.div_ceil(r));
    ensure(transfer >= pooled, "lost device transfers")?;
    let occupancy = |t: u64| device.starts * t + transfer;
    let device_ns = max_start(|t| occupancy(t) <= BUDGET)?;
    let subset = |matches: fn(&str) -> bool| -> Result<Option<u64>> {
        let use_rows = rows
            .iter()
            .filter(|r| matches(&r.label))
            .collect::<Vec<_>>();
        ensure(!use_rows.is_empty(), "missing workload")?;
        max_start(|t| use_rows.iter().all(|r| p.run(r, t).ok(r)))
    };
    let foreground_ns = subset(|_| true)?;
    let reply_ns = subset(|label| matches!(label, "Reply:1" | "Reply:2"))?;
    let guarded_ns = subset(|label| matches!(label, "Guarded:1" | "Guarded:2"))?;
    let limit_ns = min_limit(foreground_ns, device_ns);
    let fail = limit_ns.map_or(0, |t| t + 1);
    let witness = rows.iter().find(|r| !p.run(r, fail).ok(r)).map(|r| {
        json!({"label":r.label,"late":r.late,"pending":r.pending,"budget_ns":r.budget,"n":r.n,
            "next":p.run(r,fail),"passing":limit_ns.map(|t|p.run(r,t))})
    });
    ensure(
        witness.is_some() || occupancy(fail) > BUDGET,
        "no failed service witness",
    )?;
    let at_16000 = occupancy(16_000) <= BUDGET && rows.iter().all(|r| p.run(r, 16_000).ok(r));
    ensure(
        at_16000 == limit_ns.is_some_and(|t| t >= 16_000),
        "invalid uniform 16 us decision",
    )?;
    Ok(json!({"seal":p.seal,"rate":p.rate,"link_gbps":p.link,
        "requires_full_separation":p.link>100,
        "transfer_ns":transfer,"undercharge_if_pooled_ns":transfer-pooled,
        "limit_ns":limit_ns,"foreground_ns":foreground_ns,"device_ns":device_ns,
        "reply_ns":reply_ns,"guarded_ns":guarded_ns,"at_16000":at_16000,
        "next_ns":fail,"next_device_busy_ns":occupancy(fail),
        "device_busy_ns":limit_ns.map(occupancy),"failed_row":witness}))
}

/// Ordered panel: predecessor, Guarded vote, Reply vote, terminal proof, busiest-device ns per s.
pub(super) fn panel(
    rows: &[Row],
    stock: &Stock,
    seal: usize,
    link: u64,
    times: [u64; 5],
) -> Result<Value> {
    ensure(
        seal < 2
            && LINKS.contains(&link)
            && (link == 100 || stock.path == Path::Detached)
            && times.iter().all(|n| (1..=10_000_000_000).contains(n)),
        "invalid measured duties",
    )?;
    let p = Tuple {
        path: stock.path,
        seal,
        rate: None,
        link,
        load: stock.load(),
    };
    let mut worst = None;
    for row in rows {
        let vote = if vote_size(&row.label) == 24_576 {
            times[1]
        } else {
            times[2]
        };
        let bill = p.charge(row, |_| [times[0], vote, times[3]]);
        let slack = (row.budget as i64 - bill.elapsed as i64)
            .min((4 * row.budget) as i64 - bill.cpu as i64)
            .div_euclid(row.n as i64);
        if worst.as_ref().is_none_or(|(n, _)| slack < *n) {
            worst = Some((
                slack,
                json!({"label":row.label,"late":row.late,"pending":row.pending,"charge":bill}),
            ));
        }
    }
    let (margin, row) = worst.ok_or_else(|| GoalError::Invalid("empty duty panel".into()))?;
    Ok(
        json!({"margin_ns":margin,"binding":row,"timing_only":margin>=0&&times[4]<=BUDGET,
        "device_busy_ns":times[4],"hardware_verified":false,"qualification_evidence":false}),
    )
}

pub(super) fn sweep(rows: &[Vec<Row>; 2], stock: &Stock) -> Result<Value> {
    let mut points = vec![];
    for (seal, r) in rows.iter().enumerate() {
        for rate in RATES {
            for link in LINKS {
                if link != 100 && stock.path != Path::Detached {
                    continue;
                }
                let tuple = Tuple {
                    path: stock.path,
                    load: stock.load(),
                    seal,
                    rate,
                    link,
                };
                points.push(point(r, stock, tuple)?);
            }
        }
    }
    Ok(Value::Array(points))
}
