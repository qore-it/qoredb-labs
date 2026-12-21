use super::{
    graph::Graph,
    price::{Clock, Service},
    *,
};
use std::collections::BTreeMap;

const VOTES: [u64; 3] = [16_000, 32_000, 646_641];
const LOCALS: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub(super) const SHADOW: Code = [0, 0, 0, 1, 2, 2, 4, 4];
pub(super) const TRANSCRIPT: Code = [1, 0, 0, 1, 2, 2, 4, 4];

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Mode {
    pub ns: u64,
    pub lanes: u8,
    pub independent: bool,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Binding {
    pub row: usize,
    pub task: usize,
    service: Service,
    clock: Clock,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Quote {
    pub fits: usize,
    pub margin_ns: i64,
    pub binding: Binding,
    pub vote_limit_ns: Option<u64>,
}

pub(super) struct Surface<'a> {
    pub rows: Vec<Row>,
    priced: &'a [u8],
    pub cold: BTreeMap<u64, Value>,
    pub grid: Vec<[u64; 4]>,
}

impl Mode {
    fn fastest(self) -> Service {
        [500, 500, 32, 500, 16_000, 1_000, self.ns]
    }
}

struct Case<'a> {
    graph: &'a Graph,
    demands: &'a [Demand],
    rows: &'a [Row],
    wire: u64,
}

impl Case<'_> {
    fn each(&self, g: u64, service: Service, mut accept: impl FnMut(Binding, i64) -> bool) -> bool {
        for (row, r) in self.rows.iter().enumerate().filter(|(_, r)| r.g == g) {
            let old = [Demand {
                direct: r.probes,
                pull: 0,
                passes: 0,
            }];
            let tasks = if self.demands.is_empty() {
                &old
            } else {
                self.demands
            };
            for (task, &demand) in tasks.iter().enumerate() {
                let clock = self.graph.evaluate(r, service, demand, self.wire);
                let margin = clock.margin(r);
                if !accept(
                    Binding {
                        row,
                        task,
                        service,
                        clock,
                    },
                    margin,
                ) {
                    return false;
                }
            }
        }
        true
    }

    fn vote_limit(&self, g: u64, mut service: Service) -> Result<u64> {
        // At the minimum vote price even two serial validations fit within the vote.
        ensure(
            2 * (8 + 16) * service[6] < service[4],
            "vote is not on every critical path",
        )?;
        let mut spare = u64::MAX;
        let feasible = self.each(g, service, |b, m| {
            if m < 0 {
                return false;
            }
            let r = &self.rows[b.row];
            spare = spare.min((r.budget - b.clock.elapsed_ns) / r.count);
            true
        });
        ensure(
            feasible && spare != u64::MAX,
            "missing feasible vote witness",
        )?;
        service[4] += spare;
        ensure(self.each(g, service, |_, m| m >= 0), "vote ceiling failed")?;
        service[4] += 1;
        ensure(
            !self.each(g, service, |_, m| m >= 0),
            "nonmaximal vote ceiling",
        )?;
        Ok(service[4] - 1)
    }
}

impl<'a> Surface<'a> {
    pub fn new(layout: &Value, priced: &'a [u8]) -> Result<Self> {
        let mut rows = inventory::rows(layout, priced)?;
        rows.sort_by_key(|r| (!r.late, std::cmp::Reverse(r.count), r.pending));
        Ok(Self {
            rows,
            priced,
            cold: BTreeMap::new(),
            grid: inventory::grid(),
        })
    }

    pub fn quote(&mut self, graph: &Graph, mode: Mode, demands: &[Demand]) -> Result<Quote> {
        let wire = graph.wire();
        ensure(
            2 * 30_720 + wire <= 65_536,
            "insufficient verified hot stock",
        )?;
        if let std::collections::btree_map::Entry::Vacant(slot) = self.cold.entry(wire) {
            slot.insert(inventory::calendars(self.priced, wire)?);
        }
        let case = Case {
            graph,
            demands,
            rows: &self.rows,
            wire,
        };
        let mut best = None;
        let mut fits = 0;
        let mut vote_limit_ns = None;
        for (i, g) in [50, 100].into_iter().enumerate() {
            let link = &self.cold[&wire]["links"][i];
            ensure(link["g"] == g, "misbound cold route")?;
            if link["fits"] != true {
                continue;
            }
            let mut limit = None;
            case.each(g, mode.fastest(), |binding, margin| {
                if limit.as_ref().is_none_or(|(m, _)| margin < *m) {
                    limit = Some((margin, binding));
                }
                true
            });
            let (margin, binding) =
                limit.ok_or_else(|| GoalError::Invalid("no binding row".into()))?;
            if best.as_ref().is_none_or(|(m, _)| margin > *m) {
                best = Some((margin, binding));
            }
            // Only the fastest point can maximize margin. A failed monotone bound excludes its cone.
            if margin < 0 {
                continue;
            }
            let limit = case.vote_limit(g, mode.fastest())?;
            vote_limit_ns = vote_limit_ns.max(Some(limit));
            for &[check, write, rate, flight] in &self.grid {
                for local in LOCALS {
                    let mut any = false;
                    for vote in VOTES {
                        let service = [check, write, rate, flight, vote, local, mode.ns];
                        if !case.each(g, service, |_, m| m >= 0) {
                            break;
                        }
                        fits += 1;
                        any = true;
                    }
                    if !any {
                        break;
                    }
                }
            }
        }
        let (margin_ns, binding) =
            best.ok_or_else(|| GoalError::Invalid("no eligible cold link".into()))?;
        Ok(Quote {
            fits,
            margin_ns,
            binding,
            vote_limit_ns,
        })
    }

    fn fixed(&mut self, code: Code, mode: Mode, old: bool) -> Result<Quote> {
        let plan = parse(code)?;
        let g = Graph::compile(plan, mode.lanes, mode.independent)?;
        let d = [Demand {
            direct: 0,
            pull: 0,
            passes: 0,
        }];
        self.quote(&g, mode, if old { &[] } else { &d })
    }

    pub fn separate(&mut self) -> Result<Value> {
        let mut calibration = vec![];
        let base = Mode {
            ns: 100,
            lanes: 1,
            independent: false,
        };
        for (fields, margin, elapsed, cpu) in [
            (0, 1_568, 780_292_451, 704_621_736),
            (1, 1_502, 781_121_609, 705_450_894),
        ] {
            let mut code = CONTROLS[0];
            code[2] = fields;
            let quote = self.fixed(code, base, true)?;
            ensure(
                quote.margin_ns == margin
                    && quote.fits == 4
                    && quote.binding.clock
                        == Clock {
                            elapsed_ns: elapsed,
                            cpu_ns: cpu,
                        },
                "failed D074 calibrated reconstruction",
            )?;
            calibration.push(quote);
        }
        let shared = Mode { ns: 200, ..base };
        let parallel = Mode {
            independent: true,
            ..shared
        };
        let a = self.fixed(SHADOW, shared, false)?;
        let b = self.fixed(TRANSCRIPT, shared, false)?;
        let c = self.fixed(SHADOW, parallel, false)?;
        let d = self.fixed(TRANSCRIPT, parallel, false)?;
        ensure(
            a.fits > 0
                && d.fits > 0
                && a.margin_ns > b.margin_ns
                && d.margin_ns > c.margin_ns
                && a.margin_ns == c.margin_ns
                && a.binding.clock == c.binding.clock
                && b.binding.clock.cpu_ns == d.binding.clock.cpu_ns
                && [&a, &b, &c, &d]
                    .iter()
                    .all(|q| q.binding.row == a.binding.row),
            "no strict resource reversal; do not enumerate",
        )?;
        // One fixed amount of hidden validation per decision for the shadowed transcript.
        let threshold = a.margin_ns - b.margin_ns + 1;
        ensure(
            d.margin_ns - b.margin_ns == 3_200 && threshold <= 3_200,
            "unexplained validation relief",
        )?;
        let g = Graph::compile(parse(TRANSCRIPT)?, 1, true)?;
        let demand = Demand {
            direct: 0,
            pull: 0,
            passes: 0,
        };
        let compare = |hidden: i64| {
            self.rows
                .iter()
                .filter(|r| r.g == self.rows[a.binding.row].g)
                .map(|r| {
                    let mut clock = g.evaluate(r, parallel.fastest(), demand, g.wire());
                    clock.elapsed_ns += (3_200 - hidden) as u64 * r.count;
                    clock.margin(r)
                })
                .min()
        };
        ensure(
            compare(threshold - 1) == Some(a.margin_ns)
                && compare(threshold) == Some(a.margin_ns + 1),
            "non-adjacent overlap threshold",
        )?;
        Ok(
            json!({"calibration":calibration,"controls":[SHADOW,TRANSCRIPT],
            "blocking":[a,b],"overlap":[c,d],"last_nonwinning_overlap_ns":threshold-1,
            "first_winning_overlap_ns":threshold,"admitted":true}),
        )
    }
}

/// Negative control and separation gate. Never generates proposals.
pub fn admission(layout: &Value, priced: &[u8]) -> Result<Value> {
    Surface::new(layout, priced)?.separate()
}
