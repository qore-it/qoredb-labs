//! Piecewise constant offered load. Work can be in debt; no queue is a durable ACK.
use super::{Result, check, invalid, plan::*};
use crate::frontier_space as frontier;
use serde::Serialize;

pub const RESOURCES: [&str; 8] = [
    "decision_ns",
    "pool_bytes",
    "source_bytes",
    "fast_link_bytes",
    "slow_link_bytes",
    "ingress_bytes",
    "target_bytes",
    "selector_ns",
];
pub const LEVERS: [&str; 6] = [
    "decision",
    "media",
    "transfer",
    "target",
    "selection",
    "stock",
];
pub const GROUP: [u8; 8] = [1, 2, 2, 4, 4, 4, 8, 16];
pub const ALL: u8 = 63;
const STOCK: u8 = 32;
const B: u128 = 800_000_000;
const PB: u128 = 1_000_000_000_000_000;
const URGENT: u128 = 450_000_000_000;
const WEEK: u128 = 604800;
const MONTH: u128 = 2592000;
pub type Vector = [u128; 8];

#[derive(Serialize, Debug)]
pub struct Demand {
    pub from_s: u128,
    pub to_s: u128,
    pub capacity_per_s: Vector,
    pub foreground_per_s: Vector,
    pub repair_charge: Vector,
    pub repair_unit_bytes: u128,
    pub due_bytes: u128,
    pub audit_pool_per_s: u128,
    pub search_per_s: u128,
}

#[derive(Serialize, Debug)]
pub struct Model {
    pub phases: Vec<Demand>,
    pub stored_bytes: u128,
    pub growing_space_bytes: u128,
    pub available_bytes: u128,
    pub memory_bytes: u128,
    pub memory_limit: u128,
    pub guard_window_ns: u128,
    pub ordered_ns_per_s: u128,
    pub payload_growth_bytes: u128,
    pub private_slots_bytes: u128,
    pub cost_pool_bytes: u128,
    pub cost_link_bytes: u128,
    pub recovery_first: bool,
    pub queue_limit_ms: u128,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Phase {
    pub served: Vector,
    pub repair: Vector,
    pub debt: Vector,
    pub restored_bytes: u128,
    pub overdue_bytes: u128,
    pub limiting: Vec<&'static str>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub failed: u8,
    pub peak_queue_ms: u128,
    pub urgent_shortfall: u128,
    pub weekly_shortfall: u128,
    pub final_repair_debt: u128,
    pub terminal_queues: u8,
    pub queue_breaches: u8,
    pub phases: Vec<Phase>,
}

fn decision(
    w: &Window,
    s: &Scenario,
    d: Design,
    row: &frontier::Row,
    base: &frontier::Plan,
) -> (u128, u128, u128) {
    let positions = row.card.flow.positions;
    let windows = base
        .payload_bps
        .div_ceil(w.useful_bytes.into())
        .max(positions.div_ceil(w.max_positions.into()));
    let wire = |bytes: u128| (bytes * 8).div_ceil(u128::from(w.link_gbps));
    let flight = u128::from(w.flight_ns);
    let durable = u128::from(s.device.ns());
    let mut serial = durable
        + 4 * flight
        + wire(w.voter_bytes.into())
        + u128::from(w.apply_ns)
        + base.decision_cpu_ns;
    let mut checks = positions;
    let mut bytes = 0;
    match d.authority {
        Authority::Indexed => {}
        Authority::Cells => {
            let remote = (positions * u128::from(w.cross_owner_pct)).div_ceil(100);
            checks = positions
                .div_ceil(w.cells.into())
                .max((positions * u128::from(s.hot_pct)).div_ceil(100))
                + remote;
            bytes = remote * 2 * base.evidence_bytes;
            serial += (2 * flight * u128::from(w.cross_owner_pct)).div_ceil(100)
                + wire(bytes.div_ceil(windows));
        }
        Authority::Deposit => {
            // A prewritten body still needs an ordered durable reference.
            serial += durable + 2 * flight + wire(4096);
            bytes = windows * 4096 * 3;
        }
    }
    // As in D029, an eager partial index still has to handle an indexed window.
    if d.frontier().clock() != frontier::Terms::None {
        let terms = row.card.full_terms.div_ceil(windows);
        serial += wire(terms) + terms.div_ceil(base.index_bytes_ns);
    }
    let rate = windows * serial + checks * u128::from(w.validation_ns);
    (rate.div_ceil(windows), rate, bytes)
}

fn sized(base: &frontier::Plan, s: &Scenario) -> frontier::Plan {
    let mut plan = base.clone();
    for rate in [
        &mut plan.pool_bps_pb,
        &mut plan.source_bps_pb,
        &mut plan.link_bps_pb,
        &mut plan.ingress_bps_pb,
        &mut plan.target_bps_pb,
    ] {
        *rate = *rate * u128::from(s.capacity_pct) / 100;
    }
    plan
}

pub(super) struct Market<'a> {
    plan: frontier::Plan,
    scenario: &'a Scenario,
    design: Design,
    normal: frontier::Row,
    degraded: frontier::Row,
    sites: u128,
}

impl<'a> Market<'a> {
    pub fn new(base: &frontier::Plan, s: &'a Scenario, d: Design) -> Self {
        let b = sized(base, s);
        let (placement, sites) = d.placement.layout();
        let quote = |pct: u64| {
            b.price(
                frontier::Scenario {
                    small: s.small.into(),
                    private: true,
                    pb: s.pb.into(),
                    placement,
                    helper_pct: pct.into(),
                },
                d.frontier(),
            )
        };
        let normal = quote(100);
        let degraded = quote(s.helper_pct);
        Self {
            plan: b,
            scenario: s,
            design: d,
            normal,
            degraded,
            sites,
        }
    }

    pub fn price(&self, p: &Plan, owners: u64, lanes: u64) -> Result<Model> {
        let Self {
            plan: b,
            scenario: s,
            design: d,
            normal,
            degraded,
            sites,
        } = self;
        let (d, sites) = (*d, *sites);
        let card = &normal.card;
        let (window, ordered, authority_io) = decision(&p.window, s, d, normal, b);
        let geo = &p.repair;
        let pack = u128::from(geo.pack_bytes);
        let group = u128::from(geo.group_size);
        let owners = u128::from(owners);
        let lanes = u128::from(lanes);
        let (unit, due) = match d.repair {
            Repair::Group => (group, u128::from(s.due)),
            Repair::Unit => (1, 1),
        };
        let guarded = (pack * 4160).div_ceil(4096);
        let step = u128::from(geo.selector_ns)
            .max((u128::from(geo.prepare_ns) + u128::from(geo.selector_ns)).div_ceil(lanes));
        let metadata = u128::from(geo.metadata_bytes);
        let unit_bytes = unit * pack;
        let growth = card.archive * sites * MONTH;
        let entries = (card.stored + growth).div_ceil(unit_bytes);
        let directory = entries * metadata;
        let new_metadata = (card.archive * sites).div_ceil(unit_bytes) * metadata;
        let memory = entries * u128::from(geo.locator_bytes)
            + owners * (lanes * 64 * 1024 * 1024 + (lanes + 4) * 262144);
        let private = owners * (lanes + 4) * 2 * unit * (pack + 229376 + 8192);
        let space = if matches!(s.coverage, Coverage::Rotate) {
            card.rotating_space
        } else {
            card.space
        };
        let growing_space = space + ((2 * (growth + directory) + private) * 100).div_ceil(80);
        let whole = card.hot_bytes + card.share_bytes + directory.div_ceil(sites);
        let urgent = URGENT;
        check(whole >= urgent, "site size below urgent obligation")?;
        let burst = u128::from(s.burst_seconds);
        let extra_audit = (growth + directory).div_ceil(MONTH);
        let audit = card.audit + extra_audit;
        let mut from = 0;
        let mut phases = vec![];
        for (to, due_bytes) in [
            (burst, (urgent * burst).div_ceil(900)),
            (900, urgent),
            (WEEK, whole),
            (MONTH, whole),
        ] {
            let row = if from < WEEK { degraded } else { normal };
            let limits = &row.limits;
            let bill = &row.bill;
            let read = if from == 0 {
                u128::from(s.burst_pct)
            } else {
                100
            };
            let fit = &row.cold[s.coverage as usize];
            let demand = fit.search + card.point_cold + card.range;
            let more = (demand * (read - 100)).div_ceil(100);
            let other = authority_io + new_metadata + extra_audit;
            let pool = fit.pool - bill.ingress - card.repair + more + other;
            let source = fit.source - bill.fast_link + (more + other).div_ceil(bill.donors);
            let foreground = [
                ordered,
                pool,
                source,
                0,
                0,
                0,
                bill.target - card.repair + new_metadata.div_ceil(sites),
                0,
            ];
            let caps = [
                B,
                limits.pool,
                limits.source,
                limits.link,
                limits.slow,
                limits.ingress,
                limits.target,
                B * owners,
            ];
            let repair = card.repair;
            let attempts = repair.div_ceil(pack);
            let reread = (attempts * guarded * (unit - due)).div_ceil(due);
            let meta = attempts.div_ceil(due) * metadata;
            let target = 2 * repair + meta;
            let selector = (attempts * step * unit).div_ceil(2 * due);
            let charge = [
                0,
                bill.ingress + target + reread,
                bill.fast_link + reread.div_ceil(bill.donors),
                bill.fast_link,
                bill.slow_link,
                bill.ingress,
                target,
                selector,
            ];
            check(repair > 0 && !caps.contains(&0), "zero capacity or repair")?;
            phases.push(Demand {
                from_s: from,
                to_s: to,
                capacity_per_s: caps,
                foreground_per_s: foreground,
                repair_charge: charge,
                repair_unit_bytes: repair,
                due_bytes,
                audit_pool_per_s: audit,
                search_per_s: (fit.search * read).div_ceil(100),
            });
            from = to;
        }
        let totals = |index: usize| -> u128 {
            let mut previous = 0;
            phases
                .iter()
                .map(|phase| {
                    let repair = phase.due_bytes - previous;
                    previous = phase.due_bytes;
                    phase.foreground_per_s[index] * (phase.to_s - phase.from_s)
                        + (repair * phase.repair_charge[index]).div_ceil(phase.repair_unit_bytes)
                })
                .sum()
        };
        Ok(Model {
            cost_pool_bytes: totals(1),
            cost_link_bytes: totals(5),
            phases,
            stored_bytes: card.stored,
            growing_space_bytes: growing_space,
            available_bytes: u128::from(s.space_multiple) * u128::from(s.pb) * PB,
            memory_bytes: memory,
            memory_limit: b.resident_bytes,
            guard_window_ns: window,
            ordered_ns_per_s: ordered,
            payload_growth_bytes: MONTH * b.payload_bps,
            private_slots_bytes: private,
            recovery_first: d.priority == Priority::Recovery,
            queue_limit_ms: p.window.queue_limit_ms.into(),
        })
    }
}

impl Model {
    pub fn build(p: &Plan, base: &frontier::Plan, s: &Scenario, d: Design) -> Result<Self> {
        Market::new(base, s, d).price(p, s.owners, s.lanes)
    }

    pub fn run(&self, ideal: u8, trace: bool) -> Result<Outcome> {
        let mut out = Outcome::default();
        if ideal & STOCK == 0
            && (self.growing_space_bytes > self.available_bytes
                || self.memory_bytes > self.memory_limit)
        {
            out.failed |= STOCK;
        }
        let mut restored = 0;
        let mut debt = [0; 8];
        for p in &self.phases {
            let span = p.to_s - p.from_s;
            let pending = p.due_bytes - restored;
            let mut allowed = pending;
            let mut demand = [0; 8];
            let mut capacity = [0; 8];
            let mut bound = [pending; 8];
            for (i, group) in GROUP.iter().enumerate() {
                demand[i] = debt[i] + p.foreground_per_s[i] * span;
                let work = |n: u128| (p.repair_charge[i] * n).div_ceil(p.repair_unit_bytes);
                capacity[i] = if ideal & group == 0 {
                    p.capacity_per_s[i] * span
                } else {
                    demand[i] + work(pending)
                };
                let available = if self.recovery_first {
                    capacity[i]
                } else {
                    capacity[i].saturating_sub(demand[i])
                };
                bound[i] = (available * p.repair_unit_bytes)
                    .checked_div(p.repair_charge[i])
                    .unwrap_or(pending);
                allowed = allowed.min(bound[i]);
            }
            restored += allowed;
            let mut phase = Phase {
                restored_bytes: allowed,
                overdue_bytes: pending - allowed,
                ..Phase::default()
            };
            let deadline = p.to_s == 900 || p.to_s == WEEK;
            for i in 0..8 {
                let repair = (p.repair_charge[i] * allowed).div_ceil(p.repair_unit_bytes);
                let remaining = capacity[i]
                    .checked_sub(repair)
                    .ok_or_else(|| invalid("unfunded repair"))?;
                let paid = demand[i].min(remaining);
                debt[i] = demand[i] - paid;
                let ms = (debt[i] * 1000).div_ceil(p.capacity_per_s[i]);
                out.peak_queue_ms = out.peak_queue_ms.max(ms);
                if ms > self.queue_limit_ms {
                    out.failed |= GROUP[i];
                    out.queue_breaches |= 1 << i;
                }
                if p.to_s == MONTH && debt[i] > 0 {
                    out.failed |= GROUP[i];
                    out.terminal_queues |= 1 << i;
                }
                if allowed < pending && bound[i] == allowed {
                    if deadline || p.to_s == MONTH {
                        out.failed |= GROUP[i];
                    }
                    if trace {
                        phase.limiting.push(RESOURCES[i]);
                    }
                }
                if trace {
                    phase.served[i] = paid;
                    phase.repair[i] = repair;
                    phase.debt[i] = debt[i];
                }
            }
            match p.to_s {
                900 => out.urgent_shortfall = phase.overdue_bytes,
                WEEK => out.weekly_shortfall = phase.overdue_bytes,
                MONTH => out.final_repair_debt = phase.overdue_bytes,
                _ => {}
            }
            if trace {
                out.phases.push(phase);
            }
        }
        Ok(out)
    }
}
