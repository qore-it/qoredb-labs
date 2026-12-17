//! Repair routing, query charging, and pooled/source/target costs.
use super::Input;
use super::model::{Base, GUARD_READ_BYTES, Kind, Placement};
use super::plan::{self, Plan};
use crate::order_check::{Result, require};

#[derive(Clone, Debug)]
pub(super) struct Repair {
    pub scheme: &'static str,
    pub fast_link: u128,
    pub slow_link: u128,
    pub ingress: u128,
    pub reads: u128,
    pub writes: u128,
    pub readback: u128,
    pub target_repair_io: u128,
    pub per_site_archive_write: u128,
    pub target: u128,
    pub hot_each: u128,
    pub equal_link: u128,
    pub slow_data: u128,
    pub slow_root: u128,
    pub fast_data_each: u128,
    pub fast_root_each: u128,
    pub slow_data_ppm: u128,
    pub slow_root_ppm: u128,
    pub probability_den: u128,
}

pub(super) fn slow_fraction(n: u128, k: u128) -> Result<(u128, u128)> {
    require(n >= k + 2, "invalid erasure site count")?;
    let numerator = plan::mul(k, plan::add(k, 1)?)?;
    let denominator = plan::mul(plan::sub(n, 1)?, plan::sub(n, 2)?)?;
    Ok((numerator, denominator))
}

pub(super) fn repair(base: &Base, pl: Placement) -> Result<Repair> {
    let h = base.hot_repair;
    let reads = plan::add(plan::mul(pl.k, base.c_data)?, base.c_root)?;
    let writes = plan::add(base.c_data, base.c_root)?;
    let readback = writes;
    let target_repair_io = plan::add(h, plan::add(writes, readback)?)?;
    let per_site_archive_write = plan::ceil_div(base.cold_total_rate, pl.n)?;
    let target = plan::add(plan::add(base.d, per_site_archive_write)?, target_repair_io)?;
    let mut out = Repair {
        scheme: "private_equal_split",
        fast_link: 0,
        slow_link: 0,
        ingress: 0,
        reads,
        writes,
        readback,
        target_repair_io,
        per_site_archive_write,
        target,
        hot_each: plan::ceil_div(h, 2)?,
        equal_link: 0,
        slow_data: 0,
        slow_root: 0,
        fast_data_each: 0,
        fast_root_each: 0,
        slow_data_ppm: 0,
        slow_root_ppm: 0,
        probability_den: 0,
    };
    if pl.kind == Kind::Private {
        let each = plan::ceil_div(plan::add(h, reads)?, 2)?;
        out.fast_link = each;
        out.slow_link = each;
        out.ingress = plan::mul(2, each)?;
        out.equal_link = each;
        return Ok(out);
    }
    let (data_num, p_den) = slow_fraction(pl.n, pl.k)?;
    let slow_data = plan::ceil_div(plan::mul(base.c_data, data_num)?, p_den)?;
    let fast_data_total = plan::sub(
        plan::mul(pl.k, base.c_data)?,
        plan::mul(base.c_data, data_num)? / p_den,
    )?;
    let fast_sites = plan::sub(pl.n, 3)?;
    let fast_data_each = plan::ceil_div(fast_data_total, fast_sites)?;
    let slow_root = plan::ceil_div(plan::mul(base.c_root, 2)?, p_den)?;
    let fast_root_total = plan::sub(base.c_root, plan::mul(base.c_root, 2)? / p_den)?;
    let fast_root_each = plan::ceil_div(fast_root_total, fast_sites)?;
    let slow_cold = plan::add(slow_data, slow_root)?;
    let fast_cold = plan::add(fast_data_each, fast_root_each)?;
    let hot_each = plan::ceil_div(h, 2)?;
    let fast_link = plan::add(fast_cold, hot_each)?;
    let ingress = plan::sum(&[
        slow_cold,
        plan::mul(fast_sites, fast_cold)?,
        plan::mul(2, hot_each)?,
    ])?;
    out.scheme = "slowest_helper_probability";
    out.fast_link = fast_link;
    out.slow_link = slow_cold;
    out.ingress = ingress;
    out.hot_each = hot_each;
    out.slow_data = slow_data;
    out.slow_root = slow_root;
    out.fast_data_each = fast_data_each;
    out.fast_root_each = fast_root_each;
    out.slow_data_ppm = plan::ceil_div(plan::mul(data_num, 1_000_000)?, p_den)?;
    out.slow_root_ppm = plan::ceil_div(plan::mul(2, 1_000_000)?, p_den)?;
    out.probability_den = p_den;
    Ok(out)
}

#[derive(Clone, Debug)]
pub(super) struct CostBase {
    pub shared_read: u128,
    pub pool_base: u128,
    pub source_base: u128,
    pub archive_write: u128,
    pub archive_verify: u128,
    pub ranked: u128,
    pub range: u128,
}

pub(super) fn ranked_rate(base: &Base, p: &Plan, pl: Placement) -> Result<u128> {
    let factor_num = pl.factor_num()?;
    let pages = plan::add(plan::mul(p.scope_runs, 2)?, p.rank_top)?;
    let page_num = plan::mul(plan::mul(pages, GUARD_READ_BYTES)?, factor_num)?;
    let per_query_num = plan::add(plan::mul(base.stats_guarded, pl.n)?, page_num)?;
    plan::ceil_div(plan::mul(p.search_qps, per_query_num)?, pl.n)
}

pub(super) fn cost_base(base: &Base, rep: &Repair, p: &Plan, pl: Placement) -> Result<CostBase> {
    let abandoned_twice = plan::mul(2, base.abandoned)?;
    let shared_read = plan::sum(&[
        base.conversion,
        base.subscriber,
        abandoned_twice,
        base.rewrite,
    ])?;
    let archive_write = base.cold_total_rate;
    let archive_verify = base.cold_total_rate;
    let pool_base = plan::sum(&[
        base.hot_write,
        base.hot_verify,
        archive_write,
        archive_verify,
        shared_read,
        abandoned_twice,
        base.rewrite,
        base.audit,
        rep.ingress,
        rep.target_repair_io,
    ])?;
    let peak_link = rep.fast_link.max(rep.slow_link);
    let source_base = plan::sum(&[
        peak_link,
        base.d,
        base.hot_audit_own,
        base.cold_audit_own,
        rep.per_site_archive_write,
    ])?;
    Ok(CostBase {
        shared_read,
        pool_base,
        source_base,
        archive_write,
        archive_verify,
        ranked: ranked_rate(base, p, pl)?,
        range: base.range_rate,
    })
}

#[derive(Clone, Debug)]
pub(super) struct PointRates {
    pub q: u128,
    pub actual: u128,
    pub zero_map_root: u128,
    pub ideal_one_body: u128,
}

pub(super) fn point_rates(
    input: &Input,
    p: &Plan,
    pl: Placement,
    payload: u64,
) -> Result<PointRates> {
    let q = plan::ceil_div(p.point_bps, u128::from(payload))?;
    let factor_num = pl.factor_num()?;
    let hits = u128::from(input.hits);
    let pages = u128::from(input.pages);
    let q_page = plan::mul(q, GUARD_READ_BYTES)?;
    let map = plan::mul(q_page, super::model::HAS_ROOT_PAGES)?;
    let body = plan::ceil_div(
        plan::mul(plan::mul(q_page, factor_num)?, pages)?,
        plan::mul(pl.n, hits)?,
    )?;
    let actual = plan::add(map, body)?;
    let ideal = plan::ceil_div(plan::mul(q_page, factor_num)?, pl.n)?;
    Ok(PointRates {
        q,
        actual,
        zero_map_root: body,
        ideal_one_body: ideal,
    })
}

#[derive(Clone, Debug)]
pub(super) struct Eval {
    pub point_bps: u128,
    pub queries: u128,
    pub pool: u128,
    pub source: u128,
    pub demands: [u128; 6],
}

pub(super) fn evaluate(
    cb: &CostBase,
    rep: &Repair,
    pl: Placement,
    point_bps: u128,
) -> Result<Eval> {
    let queries = plan::sum(&[point_bps, cb.range, cb.ranked])?;
    let pool = plan::add(cb.pool_base, queries)?;
    let source = plan::add(
        cb.source_base,
        plan::ceil_div(plan::add(cb.shared_read, queries)?, pl.donors())?,
    )?;
    Ok(Eval {
        point_bps,
        queries,
        pool,
        source,
        demands: [
            pool,
            source,
            rep.fast_link,
            rep.slow_link,
            rep.ingress,
            rep.target,
        ],
    })
}
