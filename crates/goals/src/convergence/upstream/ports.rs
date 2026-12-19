use super::*;
use simulation::Model;
use traffic::{Graph, Traffic};

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Service {
    pub case: &'static str,
    pub shared_gbps: Option<u64>,
    pub fabric_gbps: u64,
    pub cpu_bps: u64,
}

pub(super) fn services(p: &Plan64) -> Vec<Service> {
    let standard = Service {
        case: "separate",
        shared_gbps: None,
        fabric_gbps: p.fabric_gbps,
        cpu_bps: p.compute_bps,
    };
    let mut all = vec![standard];
    all.extend(p.links_gbps.iter().map(|&n| Service {
        case: "shared",
        shared_gbps: Some(n),
        ..standard
    }));
    let large = Service {
        shared_gbps: Some(p.helper_gbps),
        ..standard
    };
    all.push(Service {
        case: "common-cut",
        fabric_gbps: p.narrow_gbps,
        ..large
    });
    all.push(Service {
        case: "compute",
        cpu_bps: p.stress_bps,
        ..large
    });
    all
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Limit {
    pub name: &'static str,
    pub member: usize,
    pub work: u128,
    pub capacity: u128,
    pub restored_per_s: u128,
}

impl Limit {
    fn new(name: &'static str, member: usize, work: u128, capacity: u128, block: u128) -> Self {
        Self {
            name,
            member,
            work,
            capacity,
            restored_per_s: capacity * block / work,
        }
    }
    fn tighter(self, other: Limit) -> Self {
        if other.restored_per_s < self.restored_per_s {
            other
        } else {
            self
        }
    }
}

fn bandwidth(gbps: u64) -> u128 {
    u128::from(gbps) * 100_000_000
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Reservation {
    pub port: Limit,
    pub switched: Limit,
    pub cpu: Limit,
    pub shared_order: u128,
    pub ingress_cap: u128,
}

impl Reservation {
    pub fn new(p: &Plan64, t: &Traffic, s: Service, order: u64, caps: &simulation::Vector) -> Self {
        let shared_order = if s.shared_gbps.is_some() {
            u128::from(order)
        } else {
            0
        };
        let available = |i: usize| caps[if i == 5 { 4 } else { 3 }].min(bandwidth(p.helper_gbps));
        let port = (0..6)
            .map(|i| Limit::new("helper", i, t.tx[i] + t.rx[i], available(i), t.block))
            .reduce(Limit::tighter)
            .expect("six helpers");
        let cpu = (0..7)
            .map(|i| {
                Limit::new(
                    "compute",
                    i,
                    t.cpu[i],
                    u128::from(s.cpu_bps) * 4 / 5,
                    t.block,
                )
            })
            .reduce(Limit::tighter)
            .expect("seven compute endpoints");
        let switched = Limit::new(
            "fabric",
            6,
            t.fabric,
            bandwidth(s.fabric_gbps) - shared_order,
            t.block,
        );
        let ingress_cap = s.shared_gbps.map_or(caps[5], |v| caps[5].min(bandwidth(v)));
        Self {
            port,
            cpu,
            switched,
            shared_order,
            ingress_cap,
        }
    }

    pub fn bottleneck(&self) -> Limit {
        self.switched.tighter(self.cpu)
    }

    fn verify(&self, t: &Traffic, paid: u128, span: u128) -> Result<()> {
        for limit in [self.port, self.switched, self.cpu] {
            let n = limit.restored_per_s;
            check(
                n * limit.work <= limit.capacity * t.block
                    && (n + 1) * limit.work > limit.capacity * t.block
                    && (paid * limit.work).div_ceil(t.block) <= span * limit.capacity,
                "unfunded port, compute or switch",
            )?;
        }
        Ok(())
    }
}

pub(super) fn prepare(
    model: &mut Model,
    plan: &Plan,
    g: &Graph,
    t: &Traffic,
    owners: u64,
    lanes: u64,
) -> Result<()> {
    let geo = &plan.repair;
    let pack = u128::from(geo.pack_bytes);
    let add_attempts = t.extra_target.div_ceil(pack);
    let target = 2 * t.extra_target + add_attempts * u128::from(geo.metadata_bytes);
    let step = u128::from(geo.selector_ns)
        .max(u128::from(geo.prepare_ns + geo.selector_ns).div_ceil(lanes.into()));
    let source = *t
        .donor
        .iter()
        .max()
        .ok_or_else(|| invalid("missing donors"))?;
    let pool = t.donor.iter().sum::<u128>();
    model.memory_bytes += u128::from(owners) * u128::from(lanes) * g.scratch_bytes;
    for phase in &mut model.phases {
        let cost = &mut phase.repair_charge;
        check(
            phase.repair_unit_bytes == t.block
                && cost[0] == 0
                && phase.foreground_per_s[3..=5] == [0; 3]
                && cost[2] <= source
                && cost[1] <= pool + cost[6],
            "incompatible D062 demand",
        )?;
        cost[6] += target;
        cost[1] = pool + cost[6];
        cost[2] = source;
        cost[3] = t.block;
        cost[4] = t.block;
        cost[5] = t.ingress;
        cost[7] += (step * add_attempts).div_ceil(2);
    }
    model.cost_pool_bytes = cost(model, 1);
    Ok(())
}

fn cost(model: &Model, i: usize) -> u128 {
    let mut last = 0;
    model
        .phases
        .iter()
        .map(|d| {
            let added = d.due_bytes - last;
            last = d.due_bytes;
            (d.to_s - d.from_s) * d.foreground_per_s[i]
                + (added * d.repair_charge[i]).div_ceil(d.repair_unit_bytes)
        })
        .sum()
}

#[derive(Debug, Serialize)]
pub(super) struct Observation {
    pub mask: u8,
    pub reason: &'static str,
    pub queue_ms: u128,
    pub urgent: u128,
    pub week: u128,
    pub month: u128,
    pub memory_bytes: u128,
    pub pool_bytes: u128,
    pub target_ingress_bytes: u128,
    pub all_hop_bytes: u128,
    pub delivered: [u128; 4],
}

pub(super) fn run(model: &mut Model, t: &Traffic, res: &[Reservation; 2]) -> Result<Observation> {
    for (i, phase) in model.phases.iter_mut().enumerate() {
        let r = &res[usize::from(i == 3)];
        phase.capacity_per_s[3] = r.port.restored_per_s;
        phase.capacity_per_s[4] = r.bottleneck().restored_per_s;
        phase.capacity_per_s[5] = r.ingress_cap;
        phase.foreground_per_s[5] = r.shared_order;
    }
    model.cost_link_bytes = cost(model, 5);
    let out = model.run(0, true)?;
    super::super::audit::verify(model, &out)?;
    let mask = out.failed & !1;
    let mut reason = if mask & 32 != 0 { "stock" } else { "none" };
    let mut queue_ms = 0;
    let mut delivered = [0; 4];
    let mut last = 0;
    let mut all_hop_bytes = 0;
    for (i, (trace, phase)) in out.phases.iter().zip(&model.phases).enumerate() {
        let r = &res[usize::from(i == 3)];
        let span = phase.to_s - phase.from_s;
        r.verify(t, trace.restored_bytes, span)?;
        delivered[i] = trace.restored_bytes;
        all_hop_bytes +=
            ((phase.due_bytes - last) * t.fabric).div_ceil(t.block) + span * r.shared_order;
        last = phase.due_bytes;
        for lane in 1..8 {
            let ms = (trace.debt[lane] * 1000).div_ceil(phase.capacity_per_s[lane]);
            queue_ms = queue_ms.max(ms);
            let late = i > 0 && trace.limiting.contains(&simulation::RESOURCES[lane]);
            if reason == "none" && (late || ms > model.queue_limit_ms || i == 3 && ms > 0) {
                reason = match lane {
                    3 => "helper",
                    4 => r.bottleneck().name,
                    other => simulation::RESOURCES[other],
                };
            }
        }
    }
    check(
        (reason == "none") == (mask == 0),
        "unexplained calendar verdict",
    )?;
    Ok(Observation {
        mask,
        reason,
        queue_ms,
        urgent: out.urgent_shortfall,
        week: out.weekly_shortfall,
        month: out.final_repair_debt,
        memory_bytes: model.memory_bytes,
        pool_bytes: model.cost_pool_bytes,
        target_ingress_bytes: model.cost_link_bytes,
        all_hop_bytes,
        delivered,
    })
}
