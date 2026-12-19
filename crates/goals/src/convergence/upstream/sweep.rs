use super::super::{
    finite::reprice,
    plan::{Device, Scenario},
};
use super::*;
use clock::Clock;
use ports::{Observation, Reservation, Service};
use simulation::Model;
use traffic::{Graph, Traffic};

pub(super) struct Market<'a> {
    pub p: &'a Plan64,
    pub plan: &'a Plan,
    pub base: &'a frontier_space::Plan,
    pub graph: &'a Graph,
    pub order: u64,
    pub traffic: &'a [Traffic],
    pub services: &'a [Service],
}

#[derive(Clone, Debug, Default, Serialize)]
struct Crossing(Option<u64>, Option<(usize, u8, &'static str)>);

#[derive(Serialize)]
struct Band {
    service: usize,
    cells: Vec<Crossing>,
    minima: Vec<[u64; 3]>,
    witnesses: Vec<Value>,
}

#[derive(Serialize)]
pub(super) struct Row {
    route: &'static str,
    priority: &'static str,
    bands: Vec<Band>,
    phase_checks: u64,
}

fn minima(mut points: Vec<[u64; 3]>) -> Vec<[u64; 3]> {
    points.sort_unstable();
    points.dedup();
    let mut ret = vec![];
    for p in points {
        if !ret.iter().any(|q: &[u64; 3]| q[1] <= p[1] && q[2] <= p[2]) {
            ret.push(p);
        }
    }
    ret
}

impl Market<'_> {
    fn point(&self, j: usize, pct: u64) -> [u64; 3] {
        let n = self.p.lanes.len();
        [pct, 1 + (j / n) as u64, self.p.lanes[j % n]]
    }

    fn reserve(&self, m: &Model, s: Service, t: &Traffic) -> [Reservation; 2] {
        [0, 3].map(|i| Reservation::new(self.p, t, s, self.order, &m.phases[i].capacity_per_s))
    }

    fn scenario(&self, idx: usize, [pct, owners, lanes]: [u64; 3]) -> Scenario {
        let mut s = self.plan.scenarios[idx].clone();
        s.device = Device::Protected;
        s.capacity_pct = pct;
        s.owners = owners * s.pb / 2;
        s.lanes = lanes;
        s
    }

    fn boundary(
        &self,
        d: Design,
        price: [u64; 3],
        k: usize,
        i: usize,
    ) -> Result<(Observation, Reservation)> {
        let s = self.scenario(i, price);
        let mut m = Model::build(self.plan, self.base, &s, d)?;
        let t = &self.traffic[i];
        let r = self.reserve(&m, self.services[k], t);
        conservation::endpoints(&s, self.services[k], t, self.order, &r)?;
        ports::prepare(&mut m, self.plan, self.graph, t, s.owners, s.lanes)?;
        let summary = ports::run(&mut m, t, &r)?;
        check(
            reprice::outcome_mask(&m)? == summary.mask,
            "independent funding decision differs",
        )?;
        let [first, _] = r;
        Ok((summary, first))
    }

    fn validate(&self, d: Design, b: &mut Band) -> Result<()> {
        let k = b.service;
        let points = b
            .cells
            .iter()
            .enumerate()
            .filter_map(|(j, c)| c.0.map(|p| self.point(j, p)))
            .collect();
        b.minima = minima(points);
        for (j, c) in b.cells.iter().enumerate() {
            let pct = c.0.unwrap_or(self.p.max_capacity_pct);
            let point = self.point(j, pct);
            let retained = if c.0.is_some() {
                b.minima.contains(&point)
            } else {
                b.minima.is_empty() && j + 1 == b.cells.len()
            };
            if c.0.is_some() {
                for i in 0..self.traffic.len() {
                    let (out, _) = self.boundary(d, point, k, i)?;
                    check(out.mask == 0, "first passing allocation failed replay")?;
                }
            }
            if let Some((i, mask, reason)) = c.1 {
                let prior = self.point(j, pct - u64::from(c.0.is_some()));
                let (bad, res) = self.boundary(d, prior, k, i)?;
                check(
                    mask != 0 && mask == bad.mask && reason == bad.reason,
                    "altered failure witness",
                )?;
                if retained {
                    let pass = if c.0.is_some() {
                        Some(self.boundary(d, point, k, i)?.0)
                    } else {
                        None
                    };
                    b.witnesses
                        .push(json!({"point":point,"passed":pass,"failed_at":prior,
                        "failed":bad,"scenario":self.plan.scenarios[i].id,"reservation":res}));
                }
            } else {
                check(c.0 == Some(100), "missing preceding failure")?;
            }
        }
        Ok(())
    }

    pub fn search(&self, d: Design) -> Result<Row> {
        let count = self.p.max_owners_per_2pb as usize * self.p.lanes.len();
        let mut bands = (0..self.services.len())
            .map(|service| Band {
                service,
                cells: vec![Crossing::default(); count],
                minima: vec![],
                witnesses: vec![],
            })
            .collect::<Vec<_>>();
        let mut phase_checks = 0;
        for pct in 100..=self.p.max_capacity_pct {
            let mut active = (0..count)
                .map(|j| {
                    bands.iter().enumerate().fold(0u16, |bits, (k, b)| {
                        bits | (u16::from(b.cells[j].0.is_none()) << k)
                    })
                })
                .collect::<Vec<_>>();
            if active.iter().all(|v| *v == 0) {
                break;
            }
            for (i, t) in self.traffic.iter().enumerate() {
                if active.iter().all(|v| *v == 0) {
                    break;
                }
                let s = self.scenario(i, [pct, 1, 1]);
                let cached = simulation::Market::new(self.base, &s, d);
                let shape = cached.price(self.plan, s.owners, 1)?;
                let quotes = self
                    .services
                    .iter()
                    .map(|&service| self.reserve(&shape, service, t))
                    .collect::<Vec<_>>();
                for (j, mask) in active.iter_mut().enumerate() {
                    if *mask == 0 {
                        continue;
                    }
                    let [_, owners, lanes] = self.point(j, pct);
                    let owners = owners * s.pb / 2;
                    let mut m = cached.price(self.plan, owners, lanes)?;
                    ports::prepare(&mut m, self.plan, self.graph, t, owners, lanes)?;
                    for (k, res) in quotes.iter().enumerate() {
                        if *mask & (1 << k) == 0 {
                            continue;
                        }
                        let out = ports::run(&mut m, t, res)?;
                        phase_checks += 4;
                        if out.mask != 0 {
                            bands[k].cells[j].1 = Some((i, out.mask, out.reason));
                            *mask &= !(1 << k);
                        }
                    }
                }
            }
            for (j, mask) in active.into_iter().enumerate() {
                for (k, b) in bands.iter_mut().enumerate() {
                    if mask & (1 << k) != 0 {
                        b.cells[j].0 = Some(pct);
                    }
                }
            }
        }
        for band in &mut bands {
            self.validate(d, band)?;
        }
        Ok(Row {
            route: self.graph.route.key(),
            priority: d.priority.key(),
            bands,
            phase_checks,
        })
    }
}

pub(super) fn summarize(rows: &[Row], services: &[Service], clocks: &[Clock]) -> Result<Value> {
    let mut prices = vec![];
    for (k, s) in services.iter().enumerate() {
        let fits = rows
            .iter()
            .filter(|row| !row.bands[k].minima.is_empty())
            .collect::<Vec<_>>();
        let frontier = minima(
            fits.iter()
                .flat_map(|r| r.bands[k].minima.iter().copied())
                .collect(),
        );
        let designs = fits
            .iter()
            .map(|r| format!("{}:{}", r.route, r.priority))
            .collect::<Vec<_>>();
        for c in clocks {
            if s.shared_gbps.is_some_and(|rate| rate != c.gbps) {
                continue;
            }
            prices.push(json!({"service":k,"case":s.case,"gbps":c.gbps,
                "cold_fits":designs,"frontier":frontier,
                "recorded_device_ns":if fits.is_empty(){None}else{c.recorded.max_ns},
                "submitted_device_ns":if fits.is_empty(){None}else{c.submitted.max_ns},
                "recorded_at_probe":if c.recorded.probe{fits.len()}else{0},
                "submitted_at_probe":if c.submitted.probe{fits.len()}else{0}}));
        }
    }
    let cells = rows.iter().flat_map(|r| &r.bands).flat_map(|b| &b.cells);
    let trials = cells.clone().map(|c| c.0.unwrap_or(300) - 99).sum::<u64>();
    let checks = rows.iter().map(|r| r.phase_checks).sum::<u64>();
    check(
        checks >= 4 * trials && checks <= 28 * trials,
        "unchecked allocation",
    )?;
    Ok(
        json!({"designs":rows.len(),"coordinates":cells.count(),"trials":trials,"audited_phases":checks,
        "frontier_order":["capacity_pct","owners_per_2pb","lanes"],"prices":prices}),
    )
}

#[test]
fn lower_provision_does_not_dominate_a_narrower_width() {
    assert_eq!(
        minima(vec![
            [180, 2, 11],
            [179, 2, 11],
            [180, 3, 8],
            [180, 4, 8],
            [181, 2, 8]
        ]),
        [[179, 2, 11], [180, 3, 8], [181, 2, 8]]
    );
}
