//! A smaller read is a service sensitivity, not evidence about media.
use super::{
    model::{Base, Kind, Placement},
    plan::Plan,
    *,
};
use qoredb_goals::order::sector::{Arm, Pass, Probe, projection::Index};
mod routes;

pub(in crate::order_check) struct Measured<'a> {
    pub arm: &'a Arm,
    pub pack: u128,
    pub root: u128,
    pub keys: u128,
    pub versions: u128,
}

struct Price<'a> {
    plan: &'a Plan,
    pl: Placement,
    pb: u128,
    base: Base,
    cost: routing::CostBase,
    repair: routing::Repair,
    inventory: u128,
    resident: bool,
    reload: u128,
    clock: bool,
    probe: bool,
    dispersed_ceiling: u128,
}

// One close per generation. Even an adaptive close can use at most two
// adjacent daily bins of young hits. Older contributions occupy byte-time.
fn dispersed(q: u128, seconds: u128, generations: u128, space: u128) -> Result<u128> {
    const DAY: u128 = 86_400;
    require(
        seconds == 30 * DAY && generations > 0,
        "invalid dispersion horizon",
    )?;
    let hits = plan::mul(q, seconds)?;
    let variance = plan::mul(plan::mul(2, hits)?, generations)?;
    let root = variance.isqrt();
    let young = plan::sum(&[hits.div_ceil(15), root, u128::from(root * root < variance)])?;
    Ok(plan::add(
        plan::mul(512, young)?.div_ceil(seconds),
        space.div_ceil(DAY),
    )?
    .min(plan::mul(q, 512)?))
}

impl Price<'_> {
    fn evaluate(&self, traffic: u128, credit: u128) -> Result<Value> {
        let mut ev = routing::evaluate(&self.cost, &self.repair, self.pl, traffic)?;
        require(credit <= self.base.audit, "sector credit exceeds audit")?;
        ev.pool = plan::sub(ev.pool, credit)?;
        ev.demands[0] = ev.pool;
        let s = screens::screens(&ev, self.plan, self.pb)?;
        Ok(
            json!({"pool":ev.pool,"source":ev.source,"fits":s.resource_fit,"limiting":s.bottleneck,
            "provision_ppm":s.min_ppm,"failed":s.failed}),
        )
    }

    fn charge(&self, s: &Pass) -> Result<Value> {
        let hits = s.hits as u128;
        let q = self.plan.point_bps.div_ceil(472);
        let seconds = self.plan.audit_seconds;
        let n = self.pl.n;
        require(
            hits > 0 && s.requests >= s.hits && s.bill.data.iter().sum::<u64>() == s.hits as u64,
            "sector price needs a healthy trace",
        )?;
        let requests = (q * s.requests as u128).div_ceil(hits);
        let width = s.width as u128 + 64;
        let factor = self.pl.factor_num()?;
        let body = (q * width * factor).div_ceil(n);
        let routes = (q * width * u128::from(s.bill.routes)).div_ceil(hits);
        let bytes = body + routes;
        let cycles = if s.probe == Probe::Repeat {
            1
        } else {
            (q * seconds / hits).min(self.inventory)
        };
        let credit = cycles * u128::from(s.bill.credited_sectors) * 512 * (n - 2) / (seconds * n);
        let holes = (cycles * 64 * u128::from(s.bill.scrub_reads)).div_ceil(seconds);
        let shared = self.evaluate(bytes + holes, credit)?;
        let separate = self.evaluate(bytes, 0)?;
        let dispersed = self.evaluate(bytes, self.dispersed_ceiling)?;
        let paid_root = self.evaluate(bytes + holes + requests * 4160, credit)?;
        let reacquire = self.evaluate(bytes + requests * self.reload, 0)?;
        let cap = screens::capacities(self.plan, self.pb, 1_000_000).values[0];
        let due = u128::from(crate::order_check::number(&separate, "pool")?) + holes;
        let min_credit = due.saturating_sub(cap);
        let required = if min_credit == 0 {
            Some(0)
        } else if min_credit <= credit {
            Some((min_credit * 1_000_000).div_ceil(credit))
        } else {
            None
        };
        let viable = shared["fits"] == true && self.resident;
        let service_ppm = (q * u128::from(s.read_ns)).div_ceil(1000 * hits);
        Ok(json!({"mode":s.probe,"width":s.width,"requests_s":requests,
            "reads_s":(q*factor).div_ceil(n)+(q*u128::from(s.bill.routes)).div_ceil(hits),
            "body_bps":body,"route_bps":routes,"unique_cycles":cycles,"credit_bps":credit,
            "scrub_overhead_bps":holes,"minimum_credit_ppm_pool":required,
            "one_worker_ppm":service_ppm,"pass_buffer_bytes":s.bill.cached_sectors*512,
            "separate":separate,"shared":shared,"paged_root":paid_root,"reacquire":reacquire,
            "dispersed_lower_bound":dispersed,
            "resident_resource_fit":viable,"joint_device":viable && self.clock,
            "joint_probe":viable && self.probe}))
    }
}

fn row(
    p: &Plan,
    pl: Placement,
    pb: u128,
    m: &Measured<'_>,
    old: &Input,
    device: u64,
    index: Option<&Index>,
) -> Result<Value> {
    let useful = m.versions * 472;
    require(
        useful == 64 * u128::from(old.useful),
        "sector ledger density changed",
    )?;
    let book = m.root.next_multiple_of(4096) + m.keys;
    let mut base = Base::with_cold(old, p, pl, pb, Some((useful, m.pack, book)))?;
    base.reserve_first_unit()?;
    let repair = routing::repair(&base, pl)?;
    let cost = routing::cost_base(&base, &repair, p, pl)?;
    let cold = base.cold_seconds * p.payload_bps;
    let generations = cold.div_ceil(useful);
    let stamps = generations * (pl.shards() + 3) * 88;
    let selections = generations * (model::ROOT_ROUTE_BYTES + m.root);
    let resident = stamps + selections <= p.resident_bytes;
    let budget = screens::shape_budget(old.shape);
    let reload = (pl.shards() * m.pack + book) / 4096 * 4160;
    let price = Price {
        plan: p,
        pl,
        pb,
        base,
        repair,
        cost,
        inventory: cold / useful,
        resident,
        reload,
        clock: device <= budget,
        probe: p.probe_ns <= u128::from(budget),
        dispersed_ceiling: dispersed(
            p.point_bps.div_ceil(472),
            p.audit_seconds,
            generations,
            p.resident_bytes.saturating_sub(stamps + selections),
        )?,
    };
    if let Some(index) = index {
        return price.projected(m, index, generations, stamps, selections);
    }
    let passes = m.arm.acquisitions[0]
        .passes
        .iter()
        .map(|s| price.charge(s))
        .collect::<Result<Vec<_>>>()?;
    let start = price.evaluate(0, 0)?;
    let renew = 3 * (pl.shards() * m.pack + 3 * book);
    let b = &price.base;
    let r = &price.repair;
    Ok(
        json!({"shape":old.shape,"pb":pb,"k":pl.k,"n":pl.n,"passes":passes,
        "generations":generations,"stamp_bytes":stamps,"selection_bytes":selections,
        "resident_fit":resident,"resident_budget":p.resident_bytes,
        "dispersed_credit_ceiling_bps":price.dispersed_ceiling,
        "paged_stamp_fit":stamps+generations*model::ROOT_ROUTE_BYTES<=p.resident_bytes,
        "inventory":b.total_stored_inventory,"cold_archive_bps":b.cold_total_rate,
        "audit_bps":b.audit,"without_points":start,"pool_capacity":screens::capacities(p,pb,1_000_000).values[0],
        "restore_bps":b.hot_repair+r.writes,"restore_io_bps":r.target_repair_io,
        "fast_bps":r.fast_link,"slow_bps":r.slow_link,"ingress_bps":r.ingress,"target_bps":r.target,
        "budget_ns":budget,"reload_guarded_bytes":reload,"all_reloads_guarded_bytes":generations*reload,
        "renewal_bytes":renew,"renewals_day_in_erase_allowance":2*b.erasure_daily/renew}),
    )
}

fn grid(
    cases: &[Measured<'_>],
    prior: &Value,
    indexes: Option<&[Index]>,
) -> Result<(Vec<Value>, u64)> {
    let p = plan::load(FRONTIER_PLAN)?;
    let device = crate::order_check::number(prior, "device_ns")?;
    let mut rows = vec![];
    for (i, m) in cases.iter().enumerate() {
        let index = indexes
            .map(|a| a.get(i * 2).ok_or_else(|| bad("missing live projection")))
            .transpose()?;
        let shape = m.arm.shape;
        let old = prior["capacity"]["inputs"]
            .as_array()
            .and_then(|a| a.iter().find(|o| o["shape"] == json!(shape)))
            .ok_or_else(|| bad("missing sector control"))?;
        let n = |key| crate::order_check::number(old, key);
        let input = Input {
            shape,
            useful: n("useful")?,
            bytes: n("bytes")?,
            hits: n("hits")?,
            pages: n("pages")?,
        };
        for pl in Placement::all()
            .into_iter()
            .filter(|pl| pl.kind == Kind::Shared && pl.k == m.arm.k as u128)
        {
            for pb in plan::SIZES {
                rows.push(row(&p, pl, pb, m, &input, device, index)?);
            }
        }
    }
    Ok((rows, device))
}

pub(in crate::order_check) fn project(
    cases: &[Measured<'_>],
    prior: &Value,
    indexes: &[Index],
) -> Result<Value> {
    let (rows, device) = grid(cases, prior, Some(indexes))?;
    Ok(
        json!({"rows":rows,"frontier_sha256":plan::PIN,"device_ns":device,
        "assumptions":[
        "All D051 inventories and reservations remain. No point verification credit. Recheck all selected files on open.",
        "One resident descriptor per generation plus 66 B and all D051 stamps. No claim about kernel or allocator overhead.",
        "Mix thresholds vary the fraction of requests and generations using the compact index together at fixed width, shape and demand. The rest pay the original route.",
        "The extra-page sensitivity retrieves another guarded page per request. Selection within a closed history does not imply global routing.",
        "512 B service and the 32 us alternative clock remain hypothetical. Independent failure domains and measured power safety are required."
        ]}),
    )
}

pub(in crate::order_check) fn compare(cases: &[Measured<'_>], prior: &Value) -> Result<Value> {
    let (rows, device) = grid(cases, prior, None)?;
    Ok(
        json!({"rows":rows,"frontier_sha256":plan::PIN,"device_ns":device,
        "assumptions":[
            "D049 hot ledger, urgent restore and six screens. Three page-rounded roots with three route files. Uniform two-site omissions.",
            "512 B host sensitivity and 4096 B control, plus 64 B per read. Preserve 200 MB/s of hits even with misses. One already selected history; no cross-history routing.",
            "Distinct direct sectors per completed disjoint sweep only. Reserve full hole request overhead, no donor or route credit. Page reads must avoid the complete page to share.",
            "One root and outer selection plus pack and route stamps per generation, excluding paths, kernel resources and active pass buffers. Paged root adds one guarded page per request.",
            "Alternative independent uniform generation assignment of hits. Empty start, one adaptive close per generation per month. Bound mean savings even with free hole requests, no repetitions and no losses of credit.",
            "Reacquire reads all packs, one root and one full route file per request. No credit persists. Whole-generation renewal is a price, not erasure evidence.",
            "Worker load is extrapolated from healthy local observed durations, not a sustained capacity. No device or media service has qualified."
        ]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispersion_rounds_the_second_moment_up_and_caps_at_all_payloads() {
        let seconds = 30 * 86400;
        assert_eq!(dispersed(1, seconds, 1, 0).unwrap(), 35);
        assert_eq!(dispersed(1, seconds, 1, 86401).unwrap(), 37);
        assert_eq!(dispersed(1, seconds, 1, 1_000_000_000).unwrap(), 512);
        assert!(dispersed(1, 0, 1, 0).is_err());
        assert!(dispersed(u128::MAX, seconds, 1, 0).is_err());
    }
}
