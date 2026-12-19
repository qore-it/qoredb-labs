//! Independent baseline audit for the convergence simulation trace.

use super::simulation::{Demand, GROUP, Model, Outcome, RESOURCES};
use crate::GoalError;

const ENDS: [u128; 3] = [900, 604_800, 2_592_000];
const URGENT: u128 = 450_000_000_000;
const PER_SECOND: u128 = 500_000_000;
const STOCK: u8 = 32;
const ALL: u8 = 63;

fn fail(message: &str) -> GoalError {
    GoalError::Invalid(message.to_string())
}

fn mul(left: u128, right: u128, message: &str) -> Result<u128, GoalError> {
    left.checked_mul(right).ok_or_else(|| fail(message))
}

fn add(left: u128, right: u128, message: &str) -> Result<u128, GoalError> {
    left.checked_add(right).ok_or_else(|| fail(message))
}

fn ceil_product(left: u128, right: u128, divisor: u128, message: &str) -> Result<u128, GoalError> {
    if divisor == 0 {
        return Err(fail(message));
    }
    let product = mul(left, right, message)?;
    Ok(product / divisor + u128::from(!product.is_multiple_of(divisor)))
}

fn repair_cost(charge: u128, bytes: u128, unit: u128) -> Result<u128, GoalError> {
    if unit == 0 {
        return Err(fail("zero repair unit"));
    }
    ceil_product(charge, bytes, unit, "repair cost overflow")
}

fn queue_ms(debt: u128, rate: u128) -> Result<u128, GoalError> {
    if rate == 0 {
        return Err(fail("zero capacity rate"));
    }
    ceil_product(debt, 1000, rate, "queue observation overflow")
}

fn validate_phases(m: &Model) -> Result<(), GoalError> {
    if m.phases.len() != 4 {
        return Err(fail("expected four phases"));
    }
    let mut from = 0u128;
    let mut due = 0u128;
    for (index, phase) in m.phases.iter().enumerate() {
        if phase.from_s != from {
            return Err(fail("phase endpoints are not contiguous"));
        }
        if index == 0 {
            if !(1..900).contains(&phase.to_s) {
                return Err(fail("burst endpoint outside 1..899"));
            }
            let burst = mul(PER_SECOND, phase.to_s, "burst due overflow")?;
            if phase.due_bytes != burst {
                return Err(fail("burst due does not match the 900 s rate"));
            }
        } else if phase.to_s != ENDS[index - 1] {
            return Err(fail("phase endpoint does not match the schedule"));
        }
        if phase.to_s <= phase.from_s {
            return Err(fail("phase span is not strictly increasing"));
        }
        if phase.repair_unit_bytes == 0 {
            return Err(fail("zero repair unit"));
        }
        if phase.capacity_per_s.contains(&0) {
            return Err(fail("zero capacity rate"));
        }
        if index == 1 && phase.due_bytes != URGENT {
            return Err(fail("900 s due is not exactly 450 GB"));
        }
        if phase.due_bytes < due {
            return Err(fail("due bytes are not monotone"));
        }
        due = phase.due_bytes;
        from = phase.to_s;
    }
    Ok(())
}

fn scheduled_total(phases: &[Demand], index: usize) -> Result<u128, GoalError> {
    let mut previous = 0u128;
    let mut total = 0u128;
    for phase in phases {
        let delta = phase
            .due_bytes
            .checked_sub(previous)
            .ok_or_else(|| fail("due bytes are not monotone"))?;
        previous = phase.due_bytes;
        let span = phase
            .to_s
            .checked_sub(phase.from_s)
            .ok_or_else(|| fail("invalid phase span"))?;
        let foreground = mul(phase.foreground_per_s[index], span, "demand overflow")?;
        let repair = repair_cost(phase.repair_charge[index], delta, phase.repair_unit_bytes)?;
        total = add(
            total,
            add(foreground, repair, "cost overflow")?,
            "cost overflow",
        )?;
    }
    Ok(total)
}

pub(super) fn verify(
    m: &super::simulation::Model,
    out: &super::simulation::Outcome,
) -> Result<(), crate::GoalError> {
    validate_phases(m)?;
    if m.guard_window_ns == 0 || m.ordered_ns_per_s < m.guard_window_ns {
        return Err(fail("invalid observation timing"));
    }
    if out.phases.len() != 4 {
        return Err(fail("trace must contain four phases"));
    }
    if m.cost_pool_bytes != scheduled_total(&m.phases, 1)?
        || m.cost_link_bytes != scheduled_total(&m.phases, 5)?
    {
        return Err(fail("cost totals do not match scheduled demand"));
    }

    let mut expected = Outcome::default();
    if m.growing_space_bytes > m.available_bytes || m.memory_bytes > m.memory_limit {
        expected.failed = STOCK;
    }
    let mut restored = 0u128;
    let mut debt = [0u128; 8];
    for (index, phase) in m.phases.iter().enumerate() {
        let span = phase.to_s - phase.from_s;
        let pending = phase
            .due_bytes
            .checked_sub(restored)
            .ok_or_else(|| fail("restored bytes exceed due bytes"))?;
        let trace = &out.phases[index];
        let allowed = trace.restored_bytes;
        let overdue = pending
            .checked_sub(allowed)
            .ok_or_else(|| fail("restored bytes exceed due bytes"))?;
        if trace.overdue_bytes != overdue {
            return Err(fail("restoration is not maximal or trace disagrees"));
        }
        restored = add(restored, allowed, "restored overflow")?;

        let deadline = phase.to_s == 900 || phase.to_s == 604_800 || phase.to_s == 2_592_000;
        let mut limiting: Vec<&'static str> = Vec::new();
        let mut blockers = 0usize;
        for lane in 0..8 {
            let foreground = mul(phase.foreground_per_s[lane], span, "demand overflow")?;
            let demand = add(debt[lane], foreground, "demand overflow")?;
            let capacity = mul(phase.capacity_per_s[lane], span, "capacity overflow")?;
            let available = if m.recovery_first {
                capacity
            } else {
                capacity.saturating_sub(demand)
            };
            let repair = repair_cost(phase.repair_charge[lane], allowed, phase.repair_unit_bytes)?;
            if repair > available {
                return Err(fail("unfunded repair or priority inversion"));
            }
            let paid = trace.served[lane];
            let lane_debt = demand
                .checked_sub(paid)
                .ok_or_else(|| fail("excess service"))?;
            let used = add(paid, repair, "service overflow")?;
            debt[lane] = lane_debt;
            if used > capacity
                || (lane_debt > 0 && used != capacity)
                || trace.repair[lane] != repair
                || trace.debt[lane] != lane_debt
            {
                return Err(fail("paid, repair or debt disagrees with conservation"));
            }
            let observed = queue_ms(lane_debt, phase.capacity_per_s[lane])?;
            expected.peak_queue_ms = expected.peak_queue_ms.max(observed);
            if observed > m.queue_limit_ms {
                expected.failed |= GROUP[lane];
                expected.queue_breaches |= 1u8 << lane;
            }
            if phase.to_s == 2_592_000 && lane_debt > 0 {
                expected.failed |= GROUP[lane];
                expected.terminal_queues |= 1u8 << lane;
            }
            if overdue > 0 && phase.repair_charge[lane] != 0 {
                let next = allowed
                    .checked_add(1)
                    .ok_or_else(|| fail("restoration boundary overflow"))?;
                let next_cost =
                    repair_cost(phase.repair_charge[lane], next, phase.repair_unit_bytes)?;
                if next_cost <= available {
                    continue;
                }
                blockers += 1;
                if deadline {
                    expected.failed |= GROUP[lane];
                }
                limiting.push(RESOURCES[lane]);
            }
        }
        if allowed < pending && blockers == 0 {
            return Err(fail("blocked restoration lacks a next-byte proof"));
        }
        if limiting != trace.limiting {
            return Err(fail("limiting names do not match blockers"));
        }
        match phase.to_s {
            900 => expected.urgent_shortfall = overdue,
            604_800 => expected.weekly_shortfall = overdue,
            2_592_000 => expected.final_repair_debt = overdue,
            _ => {}
        }
    }
    if out.failed & !ALL != 0 || out.failed != expected.failed {
        return Err(fail("failure budget mask disagrees"));
    }
    if out.queue_breaches != expected.queue_breaches
        || out.terminal_queues != expected.terminal_queues
        || out.peak_queue_ms != expected.peak_queue_ms
    {
        return Err(fail("queue latency or flags disagree"));
    }
    if out.urgent_shortfall != expected.urgent_shortfall
        || out.weekly_shortfall != expected.weekly_shortfall
        || out.final_repair_debt != expected.final_repair_debt
    {
        return Err(fail("deadline shortfalls disagree"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
