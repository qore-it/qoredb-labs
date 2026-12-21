use super::device::device_limit;
use super::plan::Plan;
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) const SLOT_BYTES: u64 = 31_232;
pub(super) const SLOT_PEAK_SECONDS: u64 = 121;
const AUDIT_SECONDS: u64 = 30 * 24 * 60 * 60;
const REPAIR_SECONDS: u64 = 7 * 24 * 60 * 60;
const DEVICE_BUDGET_NS: u64 = 800_000_000;
const SUPPORT_BYTES_NS: u128 = 32;
const DETACHED_ROUND_NS: u128 = 1_500;
const DETACHED_CPU_NS: u128 = 2_000;
const FENCE_ELAPSED: u128 = 2 * 500 + 4_096 / 32;
const FENCE_CPU: u128 = 2 * 4 * 500 + 4_096 / 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arch {
    Append,
    Local,
    Detached,
}

impl Arch {
    pub(super) fn from_name(name: &str) -> Self {
        match name {
            "append" => Self::Append,
            "local" => Self::Local,
            "detached" => Self::Detached,
            other => panic!("unknown protection architecture {other}"),
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Append => "append",
            Self::Local => "local",
            Self::Detached => "detached",
        }
    }

    pub(super) fn queued(self) -> bool {
        !matches!(self, Self::Append)
    }

    pub(super) fn slots_per_endpoint(self) -> Option<u64> {
        match self {
            Self::Append => None,
            Self::Local => Some(2),
            Self::Detached => Some(4),
        }
    }

    pub(super) fn fanout(self) -> Option<u64> {
        match self {
            Self::Append => None,
            Self::Local => Some(1),
            Self::Detached => Some(3),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Traffic {
    pub(super) pool: u64,
    pub(super) source: u64,
    pub(super) target: u64,
    pub(super) wire: u64,
    pub(super) space: u64,
    pub(super) memory: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Queue {
    pub(super) slots: u64,
    pub(super) bytes: u64,
    pub(super) audit_bps: u64,
    pub(super) repair_bps: u64,
    pub(super) drain: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Clock {
    pub(super) seal: u64,
    pub(super) rate: Option<u64>,
    pub(super) link_gbps: u64,
    pub(super) limit_ns: Option<u64>,
    pub(super) foreground_ns: Option<u64>,
    pub(super) device_ns: Option<u64>,
    pub(super) reply_ns: Option<u64>,
    pub(super) guarded_ns: Option<u64>,
    pub(super) at_16000: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub(super) name: &'static str,
    pub(super) traffic: Traffic,
    pub(super) queue: Option<Queue>,
    pub(super) clocks: Vec<Clock>,
}

pub(super) struct Surface {
    pub(super) plan: Plan,
    pub(super) rows: [Vec<Row>; 2],
    pub(super) entries: Vec<Entry>,
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub(super) label: String,
    pub(super) count: u64,
    pub(super) budget_ns: u64,
    pub(super) non_device_ns: u64,
    pub(super) cpu_ns: u64,
}

pub(super) fn ceil_div(a: u128, b: u128) -> u128 {
    assert!(b > 0, "zero divisor");
    if a == 0 { 0 } else { (a - 1) / b + 1 }
}

fn as_u64(value: u128, what: &str) -> u64 {
    u64::try_from(value).unwrap_or_else(|_| panic!("{what} exceeds u64: {value}"))
}

pub(super) fn rows_for_seal(d076: &Value, seal: usize) -> Vec<Row> {
    let routes = d076.as_array().expect("D076 prices array");
    assert_eq!(routes.len(), 8, "D076 route count");
    let direct = &routes[0];
    assert_eq!(direct["name"], "direct", "D076 first route");
    let ceilings = direct["ceilings"].as_array().expect("D076 ceilings");
    assert_eq!(ceilings.len(), 2, "D076 ceiling count");
    let ceiling = ceilings
        .iter()
        .filter(|c| c["seal"] == seal as u64)
        .collect::<Vec<_>>();
    assert_eq!(ceiling.len(), 1, "D076 ceiling seal {seal}");
    let raw = ceiling[0]["rows"].as_array().expect("D076 rows");
    assert_eq!(raw.len(), 56, "D076 direct row count at seal {seal}");
    let rows = raw
        .iter()
        .map(|r| Row {
            label: r["label"].as_str().expect("row label").to_string(),
            count: r["count"].as_u64().expect("row count"),
            budget_ns: r["budget_ns"].as_u64().expect("row budget"),
            non_device_ns: r["non_device_ns"].as_u64().expect("row non-device"),
            cpu_ns: r["cpu_ns"].as_u64().expect("row cpu"),
        })
        .collect::<Vec<_>>();
    let labels = rows
        .iter()
        .map(|r| r.label.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(labels.len(), 14, "D076 direct labels at seal {seal}");
    assert!(rows.iter().all(|r| r.count > 0 && r.budget_ns > 0));
    assert!(labels.contains("Reply:1") && labels.contains("Reply:2"));
    assert!(labels.contains("Guarded:1") && labels.contains("Guarded:2"));
    assert!(labels.iter().any(|l| l.starts_with("steady:")));
    rows
}

fn vote_bytes(row: &Row, plan: &Plan) -> u64 {
    let label = row.label.as_str();
    if label.starts_with("steady:") || matches!(label, "Guarded:1" | "Guarded:2") {
        plan.vote_bytes[0]
    } else {
        plan.vote_bytes[1]
    }
}

pub(super) fn queue_spec(arch: Arch, plan: &Plan) -> (Traffic, Option<Queue>) {
    let n = u128::from(plan.decisions_s);
    let reserve = u128::from(plan.reserve_percent);
    let m = ceil_div(
        n * u128::from(plan.recover_seconds),
        u128::from(plan.drain_window_seconds()),
    );
    let wall = 4 * n * u128::from(SLOT_BYTES);
    let drain = 4 * m * u128::from(SLOT_BYTES);
    let Some(k) = arch.slots_per_endpoint() else {
        assert_eq!(arch, Arch::Append);
        return (
            Traffic {
                pool: 0,
                source: 0,
                target: 0,
                wire: 0,
                space: 0,
                memory: 0,
            },
            None,
        );
    };
    let fanout = u128::from(arch.fanout().unwrap());
    let k128 = u128::from(k);
    let slots_peak = k128 * u128::from(SLOT_PEAK_SECONDS) * n;
    let slots = ceil_div(slots_peak * 100, 100 - reserve);
    let slots = as_u64(slots, "queue slots");
    let bytes = as_u64(u128::from(slots) * u128::from(SLOT_BYTES), "queue bytes");
    let audit_units = ceil_div(u128::from(slots), u128::from(AUDIT_SECONDS));
    let repair_units = ceil_div(u128::from(slots), u128::from(REPAIR_SECONDS));
    let audit = as_u64(audit_units * u128::from(SLOT_BYTES), "audit bps");
    let repair = as_u64(repair_units * u128::from(SLOT_BYTES), "repair bps");
    let q = u128::from(SLOT_BYTES);
    let a = u128::from(audit);
    let r = u128::from(repair);
    let pool = fanout * (wall + 2 * drain) + 2 * (drain - wall) + 3 * a + 3 * r;
    let source = k128 * q * (n + 2 * m) + a + r;
    assert!(m >= n, "drain below ingest");
    let target = 4 * q * (m - n) + 2 * r;
    let wire = match arch {
        Arch::Local => r,
        Arch::Detached => r + 3 * wall + drain,
        Arch::Append => unreachable!(),
    };
    let space = 3 * u128::from(bytes);
    let memory = 3 * (64 * u128::from(slots) + 2 * q);
    (
        Traffic {
            pool: as_u64(pool, "pool traffic"),
            source: as_u64(source, "source traffic"),
            target: as_u64(target, "target traffic"),
            wire: as_u64(wire, "wire traffic"),
            space: as_u64(space, "space"),
            memory: as_u64(memory, "memory"),
        },
        Some(Queue {
            slots,
            bytes,
            audit_bps: audit,
            repair_bps: repair,
            drain: as_u64(m, "drain"),
        }),
    )
}

pub(super) struct Context<'a> {
    pub(super) plan: &'a Plan,
    pub(super) arch: Arch,
    pub(super) traffic: &'a Traffic,
    pub(super) seal: u64,
    pub(super) rate: Option<u64>,
    pub(super) link_gbps: u64,
}

impl Context<'_> {
    fn stages(&self, row: &Row) -> [u128; 3] {
        let tag = if self.arch.queued() {
            u128::from(self.plan.queue_tag_bytes)
        } else {
            0
        };
        let h = u128::from(self.plan.handoff_bytes) + tag;
        let v = u128::from(vote_bytes(row, self.plan)) + tag;
        let c = u128::from(self.plan.seal_bytes);
        match self.arch {
            Arch::Detached => [h, 3 * v, 2 * c],
            Arch::Append | Arch::Local => [h, v, c],
        }
    }

    fn transfer(&self, bytes: u128) -> u128 {
        match self.rate {
            None => 0,
            Some(rate) => ceil_div(bytes, u128::from(rate)),
        }
    }

    pub(super) fn support_cpu(&self, budget_ns: u64) -> u128 {
        if !self.arch.queued() {
            return 0;
        }
        let traffic = u128::from(self.traffic.pool) + u128::from(self.traffic.wire);
        let pass = ceil_div(traffic, SUPPORT_BYTES_NS);
        ceil_div(pass * u128::from(budget_ns), u128::from(DEVICE_BUDGET_NS))
    }

    pub(super) fn row_totals(&self, row: &Row, t: u128) -> (i128, i128) {
        let n = u128::from(row.count);
        let c = ceil_div(n, u128::from(self.plan.seal_period));
        let stages = self.stages(row);
        let h_unit = t + self.transfer(stages[0]);
        let v_unit = (t + self.transfer(stages[1])).max(800 * u128::from(self.seal));
        let c_unit = t + self.transfer(stages[2]);
        let mut elapsed = h_unit * n + v_unit * n + c_unit * c;
        let mut cpu = 2 * (h_unit * n + c_unit * c);
        if self.arch.queued() {
            elapsed += n * FENCE_ELAPSED;
            cpu += n * FENCE_CPU;
            cpu += self.support_cpu(row.budget_ns);
        }
        if self.arch == Arch::Detached {
            let link = u128::from(self.link_gbps);
            for (bytes, count) in stages.into_iter().zip([n, n, c]) {
                elapsed += count * (DETACHED_ROUND_NS + ceil_div(24 * bytes, link));
                cpu += count * DETACHED_CPU_NS;
            }
        }
        let n_signed = row.count as i128;
        let c_signed = c as i128;
        let base_elapsed = row.non_device_ns as i128 - 1_000 * (n_signed + c_signed);
        let base_cpu = row.cpu_ns as i128 - 2_000 * (n_signed + c_signed);
        (base_elapsed + elapsed as i128, base_cpu + cpu as i128)
    }

    pub(super) fn row_fits(&self, row: &Row, t: u128) -> bool {
        let (elapsed, cpu) = self.row_totals(row, t);
        let budget = row.budget_ns as i128;
        elapsed <= budget && cpu <= 4 * budget
    }

    pub(super) fn rows_fit(&self, rows: &[Row], t: u128) -> bool {
        rows.iter().all(|r| self.row_fits(r, t))
    }

    fn row_limit(&self, row: &Row) -> Option<u64> {
        if !self.row_fits(row, 0) {
            return None;
        }
        let n = u128::from(row.count);
        let c = ceil_div(n, u128::from(self.plan.seal_period));
        let stages = self.stages(row);
        let a0 = self.transfer(stages[0]);
        let a1 = self.transfer(stages[1]);
        let a2 = self.transfer(stages[2]);
        let n_signed = row.count as i128;
        let c_signed = c as i128;
        let base_elapsed = row.non_device_ns as i128 - 1_000 * (n_signed + c_signed);
        let base_cpu = row.cpu_ns as i128 - 2_000 * (n_signed + c_signed);
        let mut queue_elapsed = 0u128;
        let mut queue_cpu = 0u128;
        if self.arch.queued() {
            queue_elapsed = n * FENCE_ELAPSED;
            queue_cpu = n * FENCE_CPU + self.support_cpu(row.budget_ns);
        }
        let mut detached_elapsed = 0u128;
        let mut detached_cpu = 0u128;
        if self.arch == Arch::Detached {
            let link = u128::from(self.link_gbps);
            for (bytes, count) in stages.into_iter().zip([n, n, c]) {
                detached_elapsed += count * (DETACHED_ROUND_NS + ceil_div(24 * bytes, link));
                detached_cpu += count * DETACHED_CPU_NS;
            }
        }
        let fixed_elapsed = base_elapsed
            + queue_elapsed as i128
            + detached_elapsed as i128
            + (n * a0 + c * a2) as i128;
        let cpu_base =
            base_cpu + queue_cpu as i128 + detached_cpu as i128 + (2 * (n * a0 + c * a2)) as i128;
        let cpu_budget = 4 * row.budget_ns as i128;
        let cpu_slope = (2 * (n + c)) as i128;
        let cpu_max = (cpu_budget - cpu_base) / cpu_slope;
        let elapsed_budget = row.budget_ns as i128;
        let min_vote = 800 * u128::from(self.seal);
        let switch = min_vote.saturating_sub(a1);
        let final_const = fixed_elapsed + (n * a1) as i128;
        let final_slope = (2 * n + c) as i128;
        let final_bound = if elapsed_budget >= final_const {
            (elapsed_budget - final_const) / final_slope
        } else {
            -1
        };
        let candidate_final = final_bound.min(cpu_max);
        if switch == 0 || u128::try_from(candidate_final).is_ok_and(|v| v >= switch) {
            if candidate_final < 0 {
                return None;
            }
            return Some(as_u64(candidate_final as u128, "foreground limit"));
        }
        let early_const = fixed_elapsed + (n * min_vote) as i128;
        let early_slope = (n + c) as i128;
        let early_bound = if elapsed_budget >= early_const {
            (elapsed_budget - early_const) / early_slope
        } else {
            -1
        };
        let candidate_early = early_bound.min(cpu_max);
        if candidate_early < 0 {
            return None;
        }
        Some(as_u64(candidate_early as u128, "foreground limit"))
    }

    fn subset_limit(&self, rows: &[&Row]) -> Option<u64> {
        assert!(!rows.is_empty(), "empty protection row subset");
        let mut limit = u64::MAX;
        for row in rows {
            limit = limit.min(self.row_limit(row)?);
        }
        Some(limit)
    }

    fn limits(&self, rows: &[Row]) -> (Option<u64>, Option<u64>, Option<u64>) {
        let all = rows.iter().collect::<Vec<_>>();
        let foreground = self.subset_limit(&all);
        let reply = rows
            .iter()
            .filter(|r| matches!(r.label.as_str(), "Reply:1" | "Reply:2"))
            .collect::<Vec<_>>();
        let guarded = rows
            .iter()
            .filter(|r| matches!(r.label.as_str(), "Guarded:1" | "Guarded:2"))
            .collect::<Vec<_>>();
        (
            foreground,
            self.subset_limit(&reply),
            self.subset_limit(&guarded),
        )
    }
}

pub(super) fn build(d076: &Value, plan: Plan) -> Surface {
    let rows = [rows_for_seal(d076, 0), rows_for_seal(d076, 1)];
    let mut entries = Vec::with_capacity(3);
    for name in &plan.architectures {
        let arch = Arch::from_name(name);
        let (traffic, queue) = queue_spec(arch, &plan);
        let links = if arch == Arch::Detached {
            plan.extra_links_gbps.clone()
        } else {
            vec![100]
        };
        let mut clocks = Vec::new();
        for seal in 0u64..=1 {
            for &rate in &plan.service_bytes_ns {
                for &link_gbps in &links {
                    let context = Context {
                        plan: &plan,
                        arch,
                        traffic: &traffic,
                        seal,
                        rate,
                        link_gbps,
                    };
                    let (foreground, reply, guarded) = context.limits(&rows[seal as usize]);
                    let device = device_limit(arch, &plan, &traffic, queue.as_ref(), rate);
                    let limit = match (foreground, device) {
                        (Some(f), Some(d)) => Some(f.min(d)),
                        _ => None,
                    };
                    clocks.push(Clock {
                        seal,
                        rate,
                        link_gbps,
                        limit_ns: limit,
                        foreground_ns: foreground,
                        device_ns: device,
                        reply_ns: reply,
                        guarded_ns: guarded,
                        at_16000: limit.is_some_and(|l| l >= 16_000),
                    });
                }
            }
        }
        entries.push(Entry {
            name: arch.name(),
            traffic,
            queue,
            clocks,
        });
    }
    Surface {
        plan,
        rows,
        entries,
    }
}
