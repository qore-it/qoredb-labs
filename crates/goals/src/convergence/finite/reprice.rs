use super::super::plan::Device;
use super::cold;
use super::*;
use simulation::{GROUP, Model};

const WEEK: u128 = 604_800;
const MONTH: u128 = 2_592_000;
const STOCK: u8 = 32;

fn allocation(prices: &Prices, index: usize) -> (u64, u64) {
    let lanes = prices.lanes.len();
    (1 + (index / lanes) as u64, prices.lanes[index % lanes])
}

fn charge_shared(model: &mut Model, gbps: u64, rate: u64) {
    let mut link = 0u128;
    for phase in &mut model.phases {
        phase.capacity_per_s[5] = phase.capacity_per_s[5].min(u128::from(gbps) * 100_000_000);
        phase.foreground_per_s[5] += u128::from(rate);
        link += u128::from(rate) * (phase.to_s - phase.from_s);
    }
    model.cost_link_bytes += link;
}

fn ceil_scaled(value: u128, scale: u128, divisor: u128) -> Result<u128> {
    if divisor == 0 {
        return Err(invalid("zero outcome divisor"));
    }
    let product = value
        .checked_mul(scale)
        .ok_or_else(|| invalid("outcome overflow"))?;
    Ok(product.div_ceil(divisor))
}

pub(in crate::convergence) fn outcome_mask(model: &Model) -> Result<u8> {
    let mut failed = if model.growing_space_bytes > model.available_bytes
        || model.memory_bytes > model.memory_limit
    {
        STOCK
    } else {
        0
    };
    let (mut restored, mut debt) = (0u128, [0u128; 8]);
    for phase in &model.phases {
        let span = phase
            .to_s
            .checked_sub(phase.from_s)
            .ok_or_else(|| invalid("invalid phase span"))?;
        let unit = phase.repair_unit_bytes;
        if unit == 0 {
            return Err(invalid("zero repair unit"));
        }
        let pending = phase
            .due_bytes
            .checked_sub(restored)
            .ok_or_else(|| invalid("restored bytes exceed due bytes"))?;
        let (mut demand, mut capacity, mut available) = ([0u128; 8], [0u128; 8], [0u128; 8]);
        let mut allowed = pending;
        for lane in 0..8 {
            let foreground = phase.foreground_per_s[lane]
                .checked_mul(span)
                .ok_or_else(|| invalid("outcome overflow"))?;
            demand[lane] = debt[lane]
                .checked_add(foreground)
                .ok_or_else(|| invalid("outcome overflow"))?;
            capacity[lane] = phase.capacity_per_s[lane]
                .checked_mul(span)
                .ok_or_else(|| invalid("outcome overflow"))?;
            available[lane] = if model.recovery_first {
                capacity[lane]
            } else {
                capacity[lane].saturating_sub(demand[lane])
            };
        }
        // Within one phase the charge for more restored bytes cannot decrease.
        let mut low = 0;
        while low < allowed {
            let proposed = low + (allowed - low).div_ceil(2);
            let mut fits = true;
            for (limit, charge) in available.iter().zip(phase.repair_charge) {
                if ceil_scaled(proposed, charge, unit)? > *limit {
                    fits = false;
                    break;
                }
            }
            if fits {
                low = proposed;
            } else {
                allowed = proposed - 1;
            }
        }
        restored = restored
            .checked_add(allowed)
            .ok_or_else(|| invalid("outcome overflow"))?;
        let overdue = pending - allowed;
        let deadline = matches!(phase.to_s, 900 | WEEK | MONTH);
        let mut blockers = 0usize;
        for lane in 0..8 {
            let charge = phase.repair_charge[lane];
            let repair = ceil_scaled(charge, allowed, unit)?;
            if repair > available[lane] {
                return Err(invalid("unfunded repair"));
            }
            let remaining = capacity[lane]
                .checked_sub(repair)
                .ok_or_else(|| invalid("unfunded repair"))?;
            let unpaid = demand[lane] - demand[lane].min(remaining);
            let observed = ceil_scaled(unpaid, 1000, phase.capacity_per_s[lane])?;
            if observed > model.queue_limit_ms || (phase.to_s == MONTH && unpaid > 0) {
                failed |= GROUP[lane];
            }
            if overdue > 0 && charge != 0 {
                let next = allowed
                    .checked_add(1)
                    .ok_or_else(|| invalid("outcome overflow"))?;
                if ceil_scaled(charge, next, unit)? > available[lane] {
                    blockers += 1;
                    if deadline {
                        failed |= GROUP[lane];
                    }
                }
            }
            debt[lane] = unpaid;
        }
        if overdue > 0 && blockers == 0 {
            return Err(invalid("blocked restoration lacks a next-byte proof"));
        }
    }
    Ok(failed & !1)
}

fn nondominated<const N: usize>(points: &[[u64; N]]) -> Vec<[u64; N]> {
    let mut unique = points.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let mut kept = Vec::new();
    for (index, point) in unique.iter().enumerate() {
        let dominated = unique.iter().enumerate().any(|(other, candidate)| {
            other != index && candidate.iter().zip(point).all(|(a, b)| a <= b)
        });
        if !dominated {
            kept.push(*point);
        }
    }
    kept
}

pub(super) fn frontiers(
    prices: &Prices,
    rows: &[cold::Candidate],
    clocks: &[hot::Profile],
    summary: &Value,
) -> Result<()> {
    let rates = summary["prices"]
        .as_array()
        .ok_or_else(|| invalid("missing price frontiers"))?;
    check(rates.len() == prices.links_gbps.len(), "missing price rate")?;
    for (k, rate) in rates.iter().enumerate() {
        check(rate["gbps"] == prices.links_gbps[k], "wrong link order")?;
        for (key, band, combined) in [
            ("dedicated", 0, false),
            ("shared", k + 1, false),
            ("coalesced_dedicated", 0, true),
            ("coalesced_shared", k + 1, true),
        ] {
            let mut cold = 0;
            let mut positive = 0;
            let mut local = 0;
            let mut twice = 0;
            let mut fits = vec![];
            let mut probe = vec![];
            let mut points = vec![];
            for r in rows {
                let link = &clocks[r.clock].links[k];
                let b = if combined {
                    &link.coalesced
                } else {
                    &link.recorded
                };
                let cells = &r.bands[band].crossings;
                if cells.iter().all(|cell| cell.0.is_none()) {
                    continue;
                }
                cold += 1;
                let max = b.ceiling_ns.unwrap_or_default();
                if max == 0 {
                    continue;
                }
                positive += 1;
                local += usize::from(max >= Device::Local.ns());
                twice += usize::from(max >= 2 * prices.probe_device_ns);
                let funded = max >= prices.probe_device_ns;
                if funded {
                    fits.push(&r.id);
                }
                for (i, cell) in cells.iter().enumerate() {
                    if let Some(pct) = cell.0 {
                        let (owners, lanes) = allocation(prices, i);
                        points.push([pct, owners, lanes, u64::MAX - max]);
                        if funded {
                            probe.push([pct, owners, lanes]);
                        }
                    }
                }
            }
            let mut limits = nondominated(&points);
            for entry in &mut limits {
                entry[3] = u64::MAX - entry[3];
            }
            check(
                rate[key]
                    == json!({"cold_designs":cold,"positive_device":positive,"probe_designs":fits,
                "two_force_at_probe":twice,"local_device":local,"frontier":limits,
                "probe_frontier":nondominated(&probe)}),
                "incorrect joint frontier or probe verdict",
            )?;
        }
    }
    Ok(())
}

fn check_crossing<F>(
    cap: Option<u64>,
    stored: Option<[u8; 3]>,
    max_pct: u64,
    mut failures: F,
) -> Result<()>
where
    F: FnMut(u64) -> Result<Option<[u8; 3]>>,
{
    match cap {
        Some(first) => {
            check((100..=max_pct).contains(&first), "capacity outside search")?;
            check(failures(first)?.is_none(), "stored capacity does not pass")?;
            if first == 100 {
                check(stored.is_none(), "failure before first pass")?;
            } else {
                let previous = failures(first - 1)?;
                check(
                    previous.is_some() && previous == stored,
                    "stored previous failure disagrees",
                )?;
            }
        }
        None => {
            let last = failures(max_pct)?;
            check(
                last.is_some() && last == stored,
                "stored terminal failure disagrees",
            )?;
        }
    }
    Ok(())
}

struct Context<'a> {
    plan: &'a Plan,
    prices: &'a Prices,
    workloads: &'a [frontier_space::Plan],
    profile: &'a hot::Profile,
    design: Design,
}

impl Context<'_> {
    fn mask(
        &self,
        shared: Option<u64>,
        index: usize,
        pct: u64,
        cal: usize,
        scenario_index: usize,
    ) -> Result<u8> {
        let base = self
            .plan
            .scenarios
            .get(scenario_index)
            .ok_or_else(|| invalid("missing cold scenario"))?;
        let work = self
            .workloads
            .get(cal)
            .ok_or_else(|| invalid("missing cold calibration"))?;
        let (owners, lanes) = allocation(self.prices, index);
        let mut scenario = base.clone();
        scenario.capacity_pct = pct;
        scenario.device = Device::Protected;
        scenario.owners = owners * base.pb / 2;
        scenario.lanes = lanes;
        let mut model = Model::build(self.plan, work, &scenario, self.design)?;
        if let Some(gbps) = shared {
            charge_shared(&mut model, gbps, self.profile.ingress_bps);
        }
        check(
            model.phases.iter().all(|phase| phase.repair_charge[0] == 0),
            "coupled decision",
        )?;
        outcome_mask(&model)
    }

    fn first_failure(
        &self,
        shared: Option<u64>,
        index: usize,
        pct: u64,
    ) -> Result<Option<[u8; 3]>> {
        for cal in 0..self.workloads.len() {
            for scenario in 0..self.plan.scenarios.len() {
                let failed = self.mask(shared, index, pct, cal, scenario)?;
                if failed != 0 {
                    return Ok(Some([cal as u8, scenario as u8, failed]));
                }
            }
        }
        Ok(None)
    }
}

pub(super) fn verify(
    plan: &Plan,
    prices: &Prices,
    workloads: &[frontier_space::Plan],
    profile: &hot::Profile,
    d: Design,
    candidate: &cold::Candidate,
) -> Result<()> {
    check(candidate.id == d.id(), "cold candidate design changed")?;
    check(
        profile.serving == d.serving && profile.terms == d.terms,
        "cold clock mismatch",
    )?;
    check(
        !workloads.is_empty() && !plan.scenarios.is_empty(),
        "missing cold regimes",
    )?;
    check(prices.max_capacity_pct >= 100, "invalid capacity ceiling")?;
    check(
        candidate.bands.len() == prices.links_gbps.len() + 1,
        "cold bands changed",
    )?;
    let count = prices.lanes.len() * prices.max_owners_per_2pb as usize;
    let context = Context {
        plan,
        prices,
        workloads,
        profile,
        design: d,
    };
    let mut trials = 0u64;
    for (band_index, band) in candidate.bands.iter().enumerate() {
        let shared = band_index
            .checked_sub(1)
            .map(|index| prices.links_gbps[index]);
        check(band.shared_gbps == shared, "cold link changed")?;
        check(band.crossings.len() == count, "cold coordinates changed")?;
        let mut points = Vec::new();
        for (index, cell) in band.crossings.iter().enumerate() {
            check_crossing(cell.0, cell.1, prices.max_capacity_pct, |pct| {
                context.first_failure(shared, index, pct)
            })?;
            let reached = cell.0.unwrap_or(prices.max_capacity_pct);
            trials = trials
                .checked_add(reached - 99)
                .ok_or_else(|| invalid("cold trial count overflow"))?;
            if let Some(cap) = cell.0 {
                let (owners, lanes) = allocation(prices, index);
                points.push([cap, owners, lanes]);
            }
        }
        check(
            band.minimal == nondominated(&points),
            "cold minimals changed",
        )?;
    }
    let regimes = (workloads.len() * plan.scenarios.len()) as u64;
    check(
        candidate.audited_phases.is_multiple_of(4)
            && candidate.audited_phases >= 4 * trials
            && candidate.audited_phases <= 4 * trials * regimes,
        "audited cold phase count disagrees",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
