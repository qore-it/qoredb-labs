use super::model::{Arch, Queue, SLOT_BYTES, Traffic, ceil_div};
use super::plan::Plan;

const DEVICE_BUDGET_NS: u64 = 800_000_000;

fn as_u64(value: u128, what: &str) -> u64 {
    u64::try_from(value).unwrap_or_else(|_| panic!("{what} exceeds u64: {value}"))
}

pub(super) fn device_load(
    arch: Arch,
    plan: &Plan,
    traffic: &Traffic,
    queue: Option<&Queue>,
) -> (u128, u128) {
    let n = u128::from(plan.decisions_s);
    let c = ceil_div(n, u128::from(plan.seal_period));
    match arch {
        Arch::Append => {
            let volume = n * (u128::from(plan.handoff_bytes) + u128::from(plan.vote_bytes[1]))
                + c * u128::from(plan.seal_bytes);
            assert_eq!(u128::from(traffic.source), 0, "append source traffic");
            (volume, 2 * n + c)
        }
        _ => {
            let queue = queue.expect("queued architecture lacks queue");
            let k = u128::from(arch.slots_per_endpoint().unwrap());
            let m = u128::from(queue.drain);
            let q = u128::from(SLOT_BYTES);
            let a = u128::from(queue.audit_bps);
            let r = u128::from(queue.repair_bps);
            let volume = k * q * (n + 2 * m) + a + r;
            assert_eq!(volume, u128::from(traffic.source), "source device volume");
            let audit_startups = (a + r) / q;
            assert!(
                (a + r).is_multiple_of(q),
                "whole-slot audit/repair startups"
            );
            let startups = 2 * n + c + 2 * k * m + audit_startups;
            (volume, startups)
        }
    }
}

pub(super) fn device_transfer(
    arch: Arch,
    plan: &Plan,
    traffic: &Traffic,
    queue: Option<&Queue>,
    rate: Option<u64>,
) -> (u128, u128) {
    let (volume, startups) = device_load(arch, plan, traffic, queue);
    let transfer = match rate {
        None => 0,
        Some(r) => {
            let r = u128::from(r);
            let n = u128::from(plan.decisions_s);
            let c = ceil_div(n, u128::from(plan.seal_period));
            match arch {
                Arch::Append => {
                    n * (ceil_div(u128::from(plan.handoff_bytes), r)
                        + ceil_div(u128::from(plan.vote_bytes[1]), r))
                        + c * ceil_div(u128::from(plan.seal_bytes), r)
                }
                Arch::Local | Arch::Detached => {
                    let q = u128::from(SLOT_BYTES);
                    assert!(volume.is_multiple_of(q), "whole-slot device volume");
                    (volume / q) * ceil_div(q, r)
                }
            }
        }
    };
    (transfer, startups)
}

pub(super) fn device_limit(
    arch: Arch,
    plan: &Plan,
    traffic: &Traffic,
    queue: Option<&Queue>,
    rate: Option<u64>,
) -> Option<u64> {
    let (transfer, startups) = device_transfer(arch, plan, traffic, queue, rate);
    let budget = u128::from(DEVICE_BUDGET_NS);
    if transfer > budget {
        return None;
    }
    Some(as_u64((budget - transfer) / startups, "device limit"))
}

pub(super) fn device_fits(
    arch: Arch,
    plan: &Plan,
    traffic: &Traffic,
    queue: Option<&Queue>,
    rate: Option<u64>,
    t: u128,
) -> bool {
    let (transfer, startups) = device_transfer(arch, plan, traffic, queue, rate);
    transfer + startups * t <= u128::from(DEVICE_BUDGET_NS)
}
