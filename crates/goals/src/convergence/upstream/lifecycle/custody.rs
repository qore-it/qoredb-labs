//! D077: simultaneous custody load on the D070 physical model.
use super::super::super::plan::{Authority, Placement, Priority, Repair, Serving};
use super::super::super::simulation::Model;
use super::super::super::{check, invalid};
use super::super::{FROZEN, base, conservation, inputs, ports, traffic, workloads};
use super::{
    Context, FRONTIER, POINTS, audit_point_extra, cost_pool, rates_with_order, sweep_point_extra,
};
use crate::{GoalError, canonical::sha256_hex};
use serde::Serialize;
use serde_json::{Value, json};

const D063_SHA256: &str = "4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322";
const BASE_ORDER_EXTRA: u64 = 392_367_616 + 12_563 * 1024;
const MAX_WIRE: u64 = 8_000_000_000;
const MAX_RATE: u64 = 50_000_000_000;
const MAX_STOCK: u64 = 50_000_000_000_000;
const ROUTE: &str = "two-fixed";
const G: u64 = 100;
const SERVICE: usize = 7;
const OWNERS: u64 = 3;
const LANES: u64 = 8;

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Load {
    pub pool: u64,
    pub source: u64,
    pub target: u64,
    pub wire: u64,
    pub space: u64,
    pub memory: u64,
}

fn validate(extra: Load) -> std::result::Result<(), GoalError> {
    check(
        extra.pool <= MAX_RATE && extra.source <= MAX_RATE && extra.target <= MAX_RATE,
        "custody rate outside bound",
    )?;
    check(extra.wire <= MAX_WIRE, "custody wire outside bound")?;
    check(
        extra.space <= MAX_STOCK && extra.memory <= MAX_STOCK,
        "custody stock outside bound",
    )?;
    Ok(())
}

fn order_extra(extra: Load) -> std::result::Result<u64, GoalError> {
    BASE_ORDER_EXTRA
        .checked_add(extra.wire)
        .ok_or_else(|| invalid("custody order overflow"))
}

pub(super) fn apply_extra(model: &mut Model, extra: Load) -> std::result::Result<(), GoalError> {
    if extra.pool == 0
        && extra.source == 0
        && extra.target == 0
        && extra.space == 0
        && extra.memory == 0
    {
        return Ok(());
    }
    model.memory_bytes = model
        .memory_bytes
        .checked_add(u128::from(extra.memory))
        .ok_or_else(|| invalid("custody memory overflow"))?;
    model.growing_space_bytes = model
        .growing_space_bytes
        .checked_add(u128::from(extra.space))
        .ok_or_else(|| invalid("custody space overflow"))?;
    for phase in &mut model.phases {
        phase.foreground_per_s[1] = phase.foreground_per_s[1]
            .checked_add(u128::from(extra.pool))
            .ok_or_else(|| invalid("custody pool overflow"))?;
        phase.foreground_per_s[2] = phase.foreground_per_s[2]
            .checked_add(u128::from(extra.source))
            .ok_or_else(|| invalid("custody source overflow"))?;
        phase.foreground_per_s[6] = phase.foreground_per_s[6]
            .checked_add(u128::from(extra.target))
            .ok_or_else(|| invalid("custody target overflow"))?;
    }
    model.cost_pool_bytes = cost_pool(model)?;
    Ok(())
}

fn audit_at(ctx: &Context, pct: u64, extra: Load) -> std::result::Result<Value, GoalError> {
    let evaluation = audit_point_extra(ctx, [pct, OWNERS, LANES], extra)?;
    Ok(json!({
        "fits": evaluation.fits,
        "observations": evaluation.observations,
    }))
}

pub fn sweep(priced: &[u8], extra: Load) -> std::result::Result<Value, GoalError> {
    validate(extra)?;
    check(
        sha256_hex(priced) == D063_SHA256,
        "changed D063 priced report",
    )?;
    let rates = rates_with_order(FRONTIER, order_extra(extra)?)?;
    let (p, prior) = inputs(FROZEN, priced)?;
    check(
        p.max_capacity_pct == 300
            && POINTS
                .iter()
                .all(|&(owners, lanes)| owners <= p.max_owners_per_2pb && p.lanes.contains(&lanes))
            && p.lanes.contains(&11)
            && p.lanes.contains(&8)
            && p.lanes.contains(&4),
        "changed D064 lifecycle menu",
    )?;
    let (plan, b, mut designs) = base()?;
    designs.retain(|d| {
        d.placement == Placement::Array8
            && d.authority == Authority::Indexed
            && d.repair == Repair::Unit
            && d.serving == Serving::Scan
    });
    check(
        designs.len() == 2 && plan.scenarios.len() == 7,
        "changed D064 control designs",
    )?;
    let design = designs
        .iter()
        .copied()
        .find(|d| d.priority == Priority::Foreground)
        .ok_or_else(|| invalid("missing foreground scan design"))?;
    check(
        design.id() == "indexed-array8-scan-none-0-unit-foreground",
        "changed D064 scan design",
    )?;
    let services = ports::services(&p);
    check(
        services.len() == 10
            && services[SERVICE].case == "shared"
            && services[SERVICE].shared_gbps == Some(G),
        "changed D064 services",
    )?;
    let service = services[SERVICE];
    let cards = workloads(&plan, &b, design, &prior)?;
    let route = traffic::Route::ALL
        .into_iter()
        .find(|r| r.key() == ROUTE)
        .ok_or_else(|| invalid("missing custody route"))?;
    let graph = route.graph();
    let traffic = cards
        .iter()
        .map(|card| {
            let t = graph.traffic(card, &p)?;
            conservation::check_traffic(&graph, card, &p, &t)?;
            Ok(t)
        })
        .collect::<std::result::Result<Vec<_>, GoalError>>()?;
    let context = Context {
        p: &p,
        plan: &plan,
        base: &b,
        design,
        graph: &graph,
        traffic: &traffic,
        service,
        rates,
    };
    let (point, _) = sweep_point_extra(&context, OWNERS, LANES, extra)?;
    let at_297 = audit_at(&context, 297, extra)?;
    let at_300 = audit_at(&context, 300, extra)?;
    Ok(json!({
        "load": extra,
        "order": rates.order,
        "g": G,
        "route": ROUTE,
        "point": point,
        "at_297": at_297,
        "at_300": at_300,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::super::simulation::Demand;
    use super::*;

    fn model(memory: u128, space: u128, foreground: [u128; 8]) -> Model {
        Model {
            phases: vec![Demand {
                from_s: 0,
                to_s: 10,
                capacity_per_s: [u128::MAX / 4; 8],
                foreground_per_s: foreground,
                repair_charge: [0; 8],
                repair_unit_bytes: 1,
                due_bytes: 0,
                audit_pool_per_s: 0,
                search_per_s: 0,
            }],
            stored_bytes: 0,
            growing_space_bytes: space,
            available_bytes: 1_000,
            memory_bytes: memory,
            memory_limit: 1_000,
            guard_window_ns: 1,
            ordered_ns_per_s: 1,
            payload_growth_bytes: 0,
            private_slots_bytes: 0,
            cost_pool_bytes: 0,
            cost_link_bytes: 0,
            recovery_first: false,
            queue_limit_ms: 0,
        }
    }

    #[test]
    fn load_bounds_reject_each_invalid_component() {
        assert!(validate(Load::default()).is_ok());
        let max = Load {
            pool: MAX_RATE,
            source: MAX_RATE,
            target: MAX_RATE,
            wire: MAX_WIRE,
            space: MAX_STOCK,
            memory: MAX_STOCK,
        };
        assert!(validate(max).is_ok());
        for (field, value) in [
            (0, MAX_RATE + 1),
            (1, MAX_RATE + 1),
            (2, MAX_RATE + 1),
            (3, MAX_WIRE + 1),
            (4, MAX_STOCK + 1),
            (5, MAX_STOCK + 1),
        ] {
            let mut over = max;
            match field {
                0 => over.pool = value,
                1 => over.source = value,
                2 => over.target = value,
                3 => over.wire = value,
                4 => over.space = value,
                _ => over.memory = value,
            }
            assert!(validate(over).is_err(), "invalid boundary {field}");
        }
        assert!(order_extra(max).is_ok());
        assert!(
            order_extra(Load {
                wire: u64::MAX,
                ..Load::default()
            })
            .is_err()
        );
    }

    #[test]
    fn base_order_and_wire_are_the_declared_integer_rates() {
        assert_eq!(u128::from(BASE_ORDER_EXTRA), 392_367_616 + 12_563 * 1024);
        let base = order_extra(Load::default()).unwrap();
        assert_eq!(base, 405_232_128);
        let cold = rates_with_order(FRONTIER, base).unwrap();
        assert_eq!(cold.order, 1_096_137_903);
        let wire = order_extra(Load {
            wire: MAX_WIRE,
            ..Load::default()
        })
        .unwrap();
        let loaded = rates_with_order(FRONTIER, wire).unwrap();
        assert_eq!(loaded.order, 1_096_137_903 + MAX_WIRE);
        assert_eq!(loaded.order, 9_096_137_903);
        assert!(loaded.order < 9_200_000_000);
    }

    #[test]
    fn extra_charges_all_lanes_space_memory_and_pool_cost() {
        let mut m = model(100, 200, [1, 2, 3, 4, 5, 6, 7, 8]);
        let extra = Load {
            pool: 11,
            source: 13,
            target: 17,
            wire: 19,
            space: 23,
            memory: 29,
        };
        apply_extra(&mut m, extra).unwrap();
        assert_eq!(m.memory_bytes, 129);
        assert_eq!(m.growing_space_bytes, 223);
        assert_eq!(m.phases[0].foreground_per_s, [1, 13, 16, 4, 5, 6, 24, 8]);
        assert_eq!(m.cost_pool_bytes, 13 * 10);
        let mut zero = model(100, 200, [1, 2, 3, 4, 5, 6, 7, 8]);
        zero.cost_pool_bytes = 42;
        apply_extra(&mut zero, Load::default()).unwrap();
        assert_eq!(zero.memory_bytes, 100);
        assert_eq!(zero.growing_space_bytes, 200);
        assert_eq!(zero.phases[0].foreground_per_s, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(zero.cost_pool_bytes, 42);
    }

    #[test]
    fn extra_charges_reject_overflow_without_saturated_answers() {
        let mut m = model(u128::MAX, 0, [0; 8]);
        assert!(
            apply_extra(
                &mut m,
                Load {
                    memory: 1,
                    ..Load::default()
                }
            )
            .is_err()
        );
        let mut m = model(0, u128::MAX, [0; 8]);
        assert!(
            apply_extra(
                &mut m,
                Load {
                    space: 1,
                    ..Load::default()
                }
            )
            .is_err()
        );
        for lane in [1usize, 2, 6] {
            let mut foreground = [0; 8];
            foreground[lane] = u128::MAX;
            let mut m = model(0, 0, foreground);
            let extra = match lane {
                1 => Load {
                    pool: 1,
                    ..Load::default()
                },
                2 => Load {
                    source: 1,
                    ..Load::default()
                },
                _ => Load {
                    target: 1,
                    ..Load::default()
                },
            };
            assert!(apply_extra(&mut m, extra).is_err());
        }
    }

    #[test]
    fn sweep_rejects_unpinned_bytes_and_invalid_wire_before_work() {
        let bad_wire = Load {
            wire: MAX_WIRE + 1,
            ..Load::default()
        };
        assert!(sweep(b"", bad_wire).is_err());
        assert!(sweep(b"not the D063 priced report", Load::default()).is_err());
        let value = serde_json::to_value(Load {
            pool: 1,
            source: 2,
            target: 3,
            wire: 4,
            space: 5,
            memory: 6,
        })
        .unwrap();
        assert_eq!(
            value,
            json!({"pool":1,"source":2,"target":3,"wire":4,"space":5,"memory":6})
        );
    }
}
