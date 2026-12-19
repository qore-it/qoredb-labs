//! Necessary growth bandwidth and the cost of each term distribution in isolation.
use super::super::{
    audit,
    plan::{Device, Placement},
    simulation::Model,
};
use super::*;

const WEEK: u128 = 604800;

fn growth(
    model: &Model,
    placement: Placement,
    card: &frontier_space::Card,
    ordered: u64,
) -> Result<Value> {
    let end = &model.phases[2];
    let r = card.cold_repair;
    // Array8 sends 5*max(x,r-x)+x, at least 3*r for any slow-helper allocation.
    let donors = match placement {
        Placement::Three => 1,
        Placement::Pair4 => 2,
        Placement::Array8 => 3,
    };
    let cost = 2 * card.hot_repair.div_ceil(2) + donors * r;
    check(
        end.to_s == WEEK
            && model.phases[..3]
                .iter()
                .all(|p| p.repair_charge[5] >= cost && p.repair_unit_bytes == card.repair),
        "growth ingress lower bound not supported",
    )?;
    let repair = (end.due_bytes * cost).div_ceil(card.repair);
    let work = repair + WEEK * u128::from(ordered);
    let ms = WEEK * 1000 + model.queue_limit_ms;
    let minimum_bps = (1000 * work).div_ceil(ms);
    let gbps = minimum_bps.div_ceil(100_000_000);
    let funds = |g: u128| g * 100_000_000 * ms >= 1000 * work;
    check(
        gbps > 0 && funds(gbps) && !funds(gbps - 1),
        "wrong lower bound on shared rate",
    )?;
    Ok(
        json!({"site_bytes":end.due_bytes,"repair_ingress_floor_bytes":repair,
        "order_bps":ordered,"necessary_shared_bps":minimum_bps,"necessary_shared_gbps":gbps}),
    )
}

fn observation(m: &Model) -> Result<Value> {
    let out = m.run(0, true)?;
    audit::verify(m, &out)?;
    let peak = m
        .phases
        .iter()
        .zip(&out.phases)
        .flat_map(|(d, p)| (1..8).map(move |i| (p.debt[i] * 1000).div_ceil(d.capacity_per_s[i])))
        .max();
    Ok(json!({"mask":out.failed & !1,"cold_peak_queue_ms":peak,
        "urgent_shortfall":out.urgent_shortfall,"weekly_shortfall":out.weekly_shortfall,
        "space_bytes":m.growing_space_bytes,"available_bytes":m.available_bytes,
        "memory_bytes":m.memory_bytes,"private_bytes":m.private_slots_bytes,
        "pool_bytes":m.cost_pool_bytes,"repair_link_bytes":m.cost_link_bytes}))
}

pub(super) fn explain(
    plan: &Plan,
    p: &Prices,
    work: &[frontier_space::Plan],
    profile: &hot::Profile,
    d: Design,
    row: &cold::Candidate,
) -> Result<Value> {
    let mut at_cap = vec![];
    let mut minimum = 0;
    for w in work {
        let mut masks = vec![];
        let mut witness = None;
        let mut floor = None;
        for base in &plan.scenarios {
            let mut s = base.clone();
            s.capacity_pct = p.max_capacity_pct;
            s.owners = p.max_owners_per_2pb * s.pb / 2;
            s.lanes = *p.lanes.last().ok_or_else(|| invalid("missing width"))?;
            s.device = Device::Protected;
            let model = Model::build(plan, w, &s, d)?;
            let result = observation(&model)?;
            if result["mask"] != 0 && witness.is_none() {
                witness = Some(json!({"scenario":s.id,"ledger":result}));
            }
            masks.push(result["mask"].clone());
            if s.id == "growth" {
                let card = w
                    .price(
                        frontier_space::Scenario {
                            pb: s.pb.into(),
                            placement: d.placement.layout().0,
                            private: true,
                            helper_pct: s.helper_pct.into(),
                            small: s.small.into(),
                        },
                        d.frontier(),
                    )
                    .card;
                let bound = growth(&model, d.placement, &card, profile.ingress_bps)?;
                minimum = minimum.max(
                    bound["necessary_shared_gbps"]
                        .as_u64()
                        .ok_or_else(|| invalid("missing bound"))?,
                );
                floor = Some(bound);
            }
        }
        check(floor.is_some(), "missing growth workload")?;
        at_cap.push(json!({"growth":floor,"dedicated_masks":masks,"first_failure":witness}));
    }
    for band in &row.bands {
        if band.shared_gbps.is_some_and(|n| n < minimum) {
            check(
                band.minimal.is_empty(),
                "claimed fit violates weekly conservation",
            )?;
        }
    }
    let mut margins = vec![];
    for &[cap, owners, lanes] in &row.bands[0].minimal {
        let index = (owners - 1) as usize * p.lanes.len()
            + p.lanes
                .iter()
                .position(|&x| x == lanes)
                .ok_or_else(|| invalid("width missing from menu"))?;
        if let Some([cal, i, mask]) = row.bands[0].crossings[index].1 {
            let mut s = plan.scenarios[usize::from(i)].clone();
            s.owners = owners * s.pb / 2;
            s.lanes = lanes;
            s.device = Device::Protected;
            let mut around = vec![];
            for pct in [cap - 1, cap] {
                s.capacity_pct = pct;
                let obs = observation(&Model::build(plan, &work[usize::from(cal)], &s, d)?)?;
                check(
                    obs["mask"] == if pct == cap { 0 } else { mask },
                    "boundary witness changed",
                )?;
                around.push(obs);
            }
            margins.push(
                json!({"point":[cap,owners,lanes],"calibration":cal,"scenario":s.id,
                "previous_then_pass":around}),
            );
        }
    }
    Ok(json!({"id":d.id(),"necessary_shared_gbps":minimum,
        "calibrations_at_max_provision":at_cap,"dedicated_margins":margins}))
}
