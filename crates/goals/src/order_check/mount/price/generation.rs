//! Change the cold record and audit coverage, not the hot budget or restore deadline.
use super::{
    model::{self, Base, Kind, Placement},
    plan::{self, Plan},
    routing, screens, *,
};
use order::value::{COHORTS, Layout};
use qoredb_goals::order;
use serde::Serialize;
mod scan;

#[derive(Clone, Copy)]
pub(in crate::order_check) struct Physical {
    pub shape: Shape,
    pub layout: Layout,
    pub k: usize,
    pub cohorts: usize,
    pub hits: u64,
    pub fragment: u64,
    pub root: u64,
    pub largest: u64,
    pub reads: [u64; 4],
    pub credit: [u64; 4],
}

const MODES: [&str; 4] = ["whole", "direct", "ordered8", "concentrated"];

#[derive(Serialize)]
struct Pass {
    mode: &'static str,
    data_bps: u64,
    route_bps: u64,
    credit_bps: u64,
    max_credit_bps: u64,
    separate_pool: u64,
    shared_pool: u64,
    with_routes_pool: u64,
    perfect_spread_pool: u64,
    separate_fits: bool,
    shared_fits: bool,
    with_routes_fits: bool,
    perfect_spread_fits: bool,
    ppm: u64,
    paid_ppm: u64,
    limiting: &'static str,
    paid_limiting: &'static str,
    minimum_grouped_ppm: Option<u64>,
}

struct Price<'a> {
    p: &'a Plan,
    input: &'a Physical,
    base: &'a Base,
    cost: &'a routing::CostBase,
    repair: &'a routing::Repair,
    pl: Placement,
    pb: u128,
}

impl Price<'_> {
    fn eval(&self, pages: u128, credit: u128) -> Result<(u128, screens::Screens)> {
        let mut ev = routing::evaluate(self.cost, self.repair, self.pl, pages)?;
        require(credit <= self.base.audit, "credit beyond full audit")?;
        // Keep the original source reservation, including its entire audit.
        ev.pool = plan::sub(ev.pool, credit)?;
        ev.demands[0] = ev.pool;
        let s = screens::screens(&ev, self.p, self.pb)?;
        Ok((ev.pool, s))
    }

    fn charge(&self, mode: usize) -> Result<Pass> {
        let r = self.input;
        let hits = u128::from(r.hits);
        let q = self.p.point_bps.div_ceil(472);
        let n = self.pl.n;
        let pages = u128::from(r.reads[mode]);
        let seen = u128::from(r.credit[mode]);
        require(seen <= pages && pages > 0, "unobserved page credit")?;
        let body = (q * 4160 * self.pl.factor_num()? * pages).div_ceil(n * hits);
        let routes = q.div_ceil(if mode == 2 { 8 } else { 1 }) * 4 * 4160;
        let seconds = self.p.audit_seconds;
        // A partial generation consumes capacity but earns no completed pass.
        let inventories = self.base.cold_seconds * self.p.payload_bps / (hits * 472);
        let traversals = (q * seconds / hits).min(inventories);
        let coverage = |cycles: u128| cycles * seen * 4096 * (n - 2) / (n * seconds);
        // A hot repetition visits only one set of generations.
        let credit = coverage(if mode == 3 {
            traversals.min(1)
        } else {
            traversals
        });
        let upper = if mode == 3 {
            credit
        } else {
            coverage(inventories).min(q * 4096 * pages / hits)
        };
        let (separate, s0) = self.eval(body, 0)?;
        let (shared, s1) = self.eval(body, credit)?;
        let (routed, s2) = self.eval(body + routes, credit)?;
        let (spread, s3) = self.eval(body, upper)?;
        Ok(Pass {
            mode: MODES[mode],
            data_bps: num(body)?,
            route_bps: num(routes)?,
            credit_bps: num(credit)?,
            max_credit_bps: num(upper)?,
            separate_pool: num(separate)?,
            shared_pool: num(shared)?,
            with_routes_pool: num(routed)?,
            perfect_spread_pool: num(spread)?,
            separate_fits: s0.resource_fit,
            shared_fits: s1.resource_fit,
            with_routes_fits: s2.resource_fit,
            perfect_spread_fits: s3.resource_fit,
            ppm: num(s1.min_ppm)?,
            paid_ppm: num(s2.min_ppm)?,
            limiting: s1.bottleneck,
            paid_limiting: s2.bottleneck,
            minimum_grouped_ppm: None,
        })
    }
}

fn threshold(alone: u64, eight: u64, capacity: u64) -> Option<u64> {
    if alone <= capacity {
        return Some(0);
    }
    if eight > capacity {
        return None;
    }
    Some(((alone - capacity) * 1_000_000).div_ceil(alone - eight))
}

fn row(
    p: &Plan,
    r: &Physical,
    pl: Placement,
    pb: u128,
    control: &Input,
    device: u64,
) -> Result<Value> {
    let units = (COHORTS / r.cohorts) as u128;
    let useful = u128::from(r.hits) * 472;
    require(
        useful == u128::from(control.useful) * COHORTS as u128
            && u128::from(r.hits) >= units
            && u128::from(r.hits).is_multiple_of(units),
        "useful density differs from control",
    )?;
    // One archive in the cold ledger is a whole measured history of 64 cohorts.
    let packed = (
        useful,
        r.fragment.into(),
        u128::from(r.root) + (units - 1) * model::ROOT_ROUTE_BYTES,
    );
    let mut base = Base::with_cold(control, p, pl, pb, Some(packed))?;
    base.reserve_first_unit()?;
    let repair = routing::repair(&base, pl)?;
    let cost = routing::cost_base(&base, &repair, p, pl)?;
    let price = Price {
        p,
        input: r,
        base: &base,
        cost: &cost,
        repair: &repair,
        pl,
        pb,
    };
    let mut passes = (0..MODES.len())
        .map(|i| price.charge(i))
        .collect::<Result<Vec<_>>>()?;
    let cap = num(screens::capacities(p, pb, 1_000_000).values[0])?;
    passes[2].minimum_grouped_ppm =
        threshold(passes[1].with_routes_pool, passes[2].with_routes_pool, cap);
    let inventories = (base.cold_seconds * p.payload_bps).div_ceil(useful);
    let memory = units * inventories * (pl.k + 2) * 88;
    let manifests = inventories * u128::from(r.root);
    let committed_routes = inventories * u128::from(r.hits) * 45;
    let budget = screens::shape_budget(r.shape);
    let credit = passes[2].credit_bps;
    let room = cap.saturating_sub(passes[2].with_routes_pool);
    let full = u128::from(r.largest);
    let isolated = full * 3;
    let paid = passes.iter().any(|x| x.with_routes_fits);
    let stamps_fit = memory <= p.resident_bytes;
    let raw = passes.iter().any(|x| x.shared_fits);
    let (no_points, _) = price.eval(0, 0)?;
    Ok(json!({
        "shape":r.shape,"layout":r.layout,"k":r.k,"cohorts":r.cohorts,"n":pl.n,"pb":pb,"passes":passes,
        "budget_ns":budget,"joint_device":paid&&stamps_fit&&device<=budget,
        "joint_probe":paid&&stamps_fit&&p.probe_ns<=u128::from(budget),"routed_fits":paid,"resolved_fits":raw,
        "resident_routes_bytes":committed_routes,"resident_reader_fit":memory+manifests+committed_routes<=p.resident_bytes,
        "scan":scan::evaluate(&price,passes[2].data_bps,device,budget)?,
        "pool_capacity":cap,"without_points":no_points,
        "cold_archive_bps":base.cold_total_rate,"inventory":base.total_stored_inventory,"audit_bps":base.audit,
        "restore_bps":base.hot_repair+repair.writes,"ingress_bps":repair.ingress,"restore_io_bps":repair.target_repair_io,
        "fast_bps":repair.fast_link,"slow_bps":repair.slow_link,"target_bps":repair.target,
        "source_base_bps":cost.source_base,"shared_base_bps":cost.shared_read,"ranking_bps":cost.ranked,
        "stamp_bytes":memory,"stamp_fit":stamps_fit,"all_manifest_bytes":manifests,
        "manifest_fit":manifests<=p.resident_bytes,
        "isolated_rewrite":{"one_generation_io_bytes":isolated,"full_replacements_per_day_in_erase_allowance":2*base.erasure_daily/isolated,
            "additional_per_day_from_ordered8_pool_margin":u128::from(room)*86400/isolated,
            "credit_at_risk_per_second":credit},
    }))
}

pub(in crate::order_check) fn compare(observed: &[Physical], prior: &Value) -> Result<Value> {
    let p = plan::load(FRONTIER_PLAN)?;
    let device = crate::order_check::number(prior, "device_ns")?;
    let inputs = prior["capacity"]["inputs"]
        .as_array()
        .ok_or_else(|| bad("no control inputs"))?;
    let mut rows = vec![];
    for r in observed {
        require(
            (2..=3).contains(&r.k)
                && [1, 8, 64].contains(&r.cohorts)
                && r.largest > 0
                && r.hits > 0
                && r.hits <= 6144,
            "invalid physical geometry",
        )?;
        let old = inputs
            .iter()
            .find(|v| v["shape"] == json!(r.shape))
            .ok_or_else(|| bad("missing old density"))?;
        let n = |field| crate::order_check::number(old, field);
        let control = Input {
            shape: r.shape,
            useful: n("useful")?,
            bytes: n("bytes")?,
            hits: n("hits")?,
            pages: n("pages")?,
        };
        for pl in Placement::all()
            .into_iter()
            .filter(|pl| pl.kind == Kind::Shared && pl.k == r.k as u128)
        {
            for pb in plan::SIZES {
                rows.push(row(&p, r, pl, pb, &control, device)?);
            }
        }
    }
    Ok(
        json!({"device_ns":device,"frontier_sha256":plan::PIN,"rows":rows,
        "assumptions":[
            "Keep D049 hot, search, repair and first-unit charges. Replace only the cold data shares and three root lengths including allocation and outer routes.",
            "200 MB/s of 472-byte hits. Resolved inputs have free routes; routed inputs pay four guarded pages per batch. Eight hits are already present in physical order, not collected by waiting.",
            "Point reads can pay once for checked systematic pages on disjoint old generations per 30 days. No parity, migrated or missing credit. Concentrated repeats reuse a single set.",
            "Perfect spread is a point-work ceiling, not a granted credit. Required grouped fraction tests pool only. Keep the full source reservation.",
            "Routed probe fits assume paged routing plus resident stamps, not full resident indexes. Stamp bytes exclude paths, OS and page indexes.",
            "Scan reserves all packs, a page-rounded root and three ancestors per generation. Only freshly verified surviving pack pages including parity can offset physical audit. No assumed permanence after restart.",
            "Scan thresholds require enough requested versions per generation. Refetch reuses its routes and adds ordered body reads only. Round physical inventories up for space, down for completed credit.",
            "All service calculations are conditional. A forced renewal reads, writes and checks an entire generation; it is not a physical deletion test."
        ]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn burst_mix_boundary_is_rounded_up() {
        assert_eq!(threshold(2, 1, 2), Some(0));
        assert_eq!(threshold(13, 4, 10), Some(333334));
        assert_eq!(threshold(13, 10, 10), Some(1000000));
        assert_eq!(threshold(13, 11, 10), None);
    }
}
