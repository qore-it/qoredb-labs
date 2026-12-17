//! Six Frontier resource screens, bottlenecks, and minimum common capacity multiplier.
use super::Input;
use super::model::{DEFAULT_BUDGET_NS, GUARDED_BUDGET_NS, SCREEN_NAMES, SLOW_PCT};
use super::plan::{self, Plan};
use super::routing::Eval;
use crate::order_check::{Result, bad, require};
use serde_json::Value;

#[derive(Clone, Copy)]
pub(super) struct Capacities {
    pub values: [u128; 6],
}

pub(super) fn capacities(p: &Plan, pb: u128, ppm: u128) -> Capacities {
    let pool = plan::capacity(p.pool_bps_pb, pb, p.reserve_pct, ppm);
    let source = plan::capacity(p.source_bps_pb, pb, p.reserve_pct, ppm);
    let link = plan::capacity(p.link_bps_pb, pb, p.reserve_pct, ppm);
    let ingress = plan::capacity(p.ingress_bps_pb, pb, p.reserve_pct, ppm);
    let target = plan::capacity(p.target_bps_pb, pb, p.reserve_pct, ppm);
    Capacities {
        values: [
            pool,
            source,
            link,
            plan::slow_capacity(link, SLOW_PCT),
            ingress,
            target,
        ],
    }
}

fn fits(demands: &[u128; 6], caps: &[u128; 6]) -> bool {
    demands.iter().zip(caps).all(|(d, c)| d <= c)
}

pub(super) fn min_ppm(ev: &Eval, p: &Plan, pb: u128) -> Result<u128> {
    if fits(&ev.demands, &capacities(p, pb, 0).values) {
        return Ok(0);
    }
    let mut hi = 1u128;
    loop {
        if fits(&ev.demands, &capacities(p, pb, hi).values) {
            break;
        }
        hi = hi
            .checked_mul(2)
            .ok_or_else(|| bad("price multiplier overflow"))?;
        require(hi <= u128::MAX / 2, "price multiplier overflow")?;
    }
    let mut lo = 0u128;
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if fits(&ev.demands, &capacities(p, pb, mid).values) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(hi)
}

#[derive(Clone, Debug)]
pub(super) struct ScreenRow {
    pub name: &'static str,
    pub demand: u128,
    pub capacity: u128,
    pub fits: bool,
    pub headroom: u128,
    pub shortfall: u128,
    pub ratio_ppm: u128,
}

#[derive(Clone, Debug)]
pub(super) struct Screens {
    pub resources: [ScreenRow; 6],
    pub failed: Vec<&'static str>,
    pub bottleneck: &'static str,
    pub resource_fit: bool,
    pub min_ppm: u128,
}

pub(super) fn screens(ev: &Eval, p: &Plan, pb: u128) -> Result<Screens> {
    let caps = capacities(p, pb, 1_000_000);
    let mut resources: Vec<ScreenRow> = Vec::with_capacity(6);
    let mut failed = Vec::new();
    let mut bottleneck = SCREEN_NAMES[0];
    let mut worst_ratio = 0u128;
    for (i, name) in SCREEN_NAMES.into_iter().enumerate() {
        let demand = ev.demands[i];
        let capacity = caps.values[i];
        require(capacity > 0, "zero capacity screen")?;
        let fits = demand <= capacity;
        let headroom = capacity.saturating_sub(demand);
        let shortfall = demand.saturating_sub(capacity);
        let ratio_ppm = plan::ceil_div(plan::mul(demand, 1_000_000)?, capacity)?;
        if !fits {
            failed.push(name);
        }
        if ratio_ppm > worst_ratio {
            worst_ratio = ratio_ppm;
            bottleneck = name;
        }
        resources.push(ScreenRow {
            name,
            demand,
            capacity,
            fits,
            headroom,
            shortfall,
            ratio_ppm,
        });
    }
    let resources: [ScreenRow; 6] = resources
        .try_into()
        .map_err(|_| bad("missing resource screen"))?;
    Ok(Screens {
        resources,
        failed: failed.clone(),
        bottleneck,
        resource_fit: failed.is_empty(),
        min_ppm: min_ppm(ev, p, pb)?,
    })
}

pub(super) fn shape_budget(shape: qoredb_goals::order::wave::Shape) -> u64 {
    if shape == qoredb_goals::order::wave::Shape::Guarded {
        GUARDED_BUDGET_NS
    } else {
        DEFAULT_BUDGET_NS
    }
}

pub(super) fn json_input(input: &Input) -> Result<Value> {
    let shape = serde_json::to_value(input.shape)?;
    Ok(serde_json::json!({
        "shape": shape,
        "useful": input.useful,
        "bytes": input.bytes,
        "hits": input.hits,
        "pages": input.pages,
    }))
}
