//! Reprice the original records in smaller, independently replaceable volumes.
use super::*;
use crate::order_check::number;
use qoredb_goals::order::sector::volume::columns::History as ColumnHistory;

pub(in crate::order_check) struct Pair<'a> {
    pub trial: &'a ColumnHistory,
    pub pack: u128,
    pub root: u128,
    pub keys: u128,
}

fn hierarchy(mut count: u128) -> (u128, u128) {
    let mut levels = 1;
    let mut nodes = 0;
    while count > 64 {
        count = count.div_ceil(64);
        nodes += count;
        levels += 1;
    }
    (levels, nodes)
}

fn max_paid(cap: u128, base: u128, route: u128) -> Option<u128> {
    let headroom = cap.checked_sub(base)?;
    Some(
        (headroom * 1_000_000)
            .checked_div(route)
            .unwrap_or(1_000_000)
            .min(1_000_000),
    )
}

fn row(x: &Pair<'_>, p: &Plan, pl: Placement, pb: u128, h: &Input, device: u64) -> Result<Value> {
    let useful = 4 * 64 * u128::from(h.useful);
    let book = x.keys + x.root.next_multiple_of(4096);
    let mut base = Base::with_cold(h, p, pl, pb, Some((useful, x.pack, book)))?;
    base.reserve_first_unit()?;
    let repair = routing::repair(&base, pl)?;
    let cost = routing::cost_base(&base, &repair, p, pl)?;
    let volumes = (base.cold_seconds * p.payload_bps).div_ceil(useful);
    let reload = (5 * x.pack + book) / 4096 * 4160;
    let renew = 3 * (5 * x.pack + 3 * book);
    let limit = p.resident_bytes / volumes;
    let budget = screens::shape_budget(Shape::Guarded);
    let price = Ledger {
        plan: p,
        pl,
        pb,
        cost,
        repair,
        reload,
        memory: p.resident_bytes,
        limit,
        budget,
        device,
    };
    let (levels, nodes) = hierarchy(volumes);
    let upper = nodes * (8 + 32 + 256 * 4) + 4;
    let empty = routing::evaluate(&price.cost, &price.repair, pl, 0)?;
    let cap = screens::capacities(p, pb, 1_000_000).values[0];
    let mut paths = vec![];
    for a in &x.trial.opens[..2] {
        require(a.missing == [0, 0], "column price needs healthy files")?;
        let directory = a
            .directories
            .iter()
            .map(Vec::len)
            .max()
            .ok_or_else(|| bad("empty column map"))? as u128;
        let leaf = a
            .leaves
            .iter()
            .map(Vec::len)
            .max()
            .ok_or_else(|| bad("empty prefix"))? as u128;
        let prefix = upper + volumes * (8 + leaf);
        let memory = prefix + volumes * (directory + model::ROOT_ROUTE_BYTES + 8 * 88);
        // One volume base plus a wide predecessor at each key's first occurrence.
        let wide = memory + volumes * (8 + 10 * ((leaf - 32) / 4));
        let mut passes = vec![];
        for s in &a.sweeps {
            let mut bill = price.access(s.work, s.width, &s.charge, s.elapsed_ns, memory)?;
            let control = x.trial.opens[0]
                .sweeps
                .iter()
                .find(|v| v.width == s.width && v.work == s.work)
                .ok_or_else(|| bad("absent paid comparison"))?;
            let route = (p.point_bps.div_ceil(472)
                * (s.width as u128 + 64)
                * u128::from(control.charge.keys))
            .div_ceil(u128::from(control.charge.hits));
            let body = u128::from(number(&bill, "body_bps")?);
            let q = u128::from(number(&bill, "requests_s")?);
            let free = empty.pool + body;
            let one = free + p.point_bps.div_ceil(472) * (s.width as u128 + 64);
            let worst = 8 * q * (s.width as u128 + 64);
            bill["one_route_per_hit_pool"] = json!(one);
            bill["paid_route_bps"] = json!(route);
            bill["max_paid_ppm_pool"] = json!(max_paid(cap, free, route));
            bill["all_segments_pool"] = json!(free + worst);
            bill["wide_map_fit"] = json!(wide <= p.resident_bytes && bill["traffic_fit"] == true);
            bill["live_checks_s_if_linear"] = json!(q * 2 * 6 * volumes);
            passes.push(bill);
        }
        paths.push(
            json!({"adaptive":a.adaptive,"directory":directory,"leaf":leaf,"prefix_bytes":prefix,
            "map_bytes":memory,"resident_fit":memory<=p.resident_bytes,
            "wide_map_bytes":wide,"wide_resident_fit":wide<=p.resident_bytes,
            "room_per_volume":p.resident_bytes.saturating_sub(memory)/volumes,"passes":passes}),
        );
    }
    let r = &price.repair;
    Ok(
        json!({"dense":x.trial.dense,"pb":pb,"k":3,"n":pl.n,"volumes":volumes,
        "levels":levels,"upper_nodes":nodes,"upper_bytes":upper,"paths":paths,
        "no_points":empty.pool,"pool_capacity":cap,"resident_budget":p.resident_bytes,
        "inventory":base.total_stored_inventory,"cold_archive_bps":base.cold_total_rate,
        "audit_bps":base.audit,"audit_credit_bps":0,"budget_ns":budget,
        "restore_bps":base.hot_repair+r.writes,"target_bps":r.target,"restore_io_bps":r.target_repair_io,
        "ingress_bps":r.ingress,"fast_bps":r.fast_link,"slow_bps":r.slow_link,
        "reload_guarded_bytes":reload,"all_reloads_guarded_bytes":volumes*reload,
        "renewal_bytes":renew,"renewals_day_in_erase_allowance":2*base.erasure_daily/renew}),
    )
}

pub(in crate::order_check) fn compare(cases: &[Pair<'_>], prior: &Value) -> Result<Value> {
    let p = plan::load(FRONTIER_PLAN)?;
    let device = number(prior, "device_ns")?;
    let h = guarded_input(prior)?;
    let mut rows = vec![];
    for x in cases {
        for pl in Placement::all()
            .into_iter()
            .filter(|v| v.kind == Kind::Shared && v.k == 3)
        {
            for pb in plan::SIZES {
                rows.push(row(x, &p, pl, pb, &h, device)?);
            }
        }
    }
    Ok(
        json!({"rows":rows,"device_ns":device,"frontier_sha256":plan::PIN,
        "assumptions":[
            "D053 Guarded budget. Four segments per volume; all roots rounded, key copies paid, one locator, eight stamps, conservative maximum directory and leaf per volume. No audit credit.",
            "Charge each leaf and 8 B offset, full 256-key upper masks at fanout 64 and a global i32 time base. Wide sensitivity adds 8 B per volume and 10 B per key for incoming links.",
            "Only two volumes and short IDs were exercised on disk. A span over 32 ticks requires fallback. All-segments prices a paid key read for each of eight segments per request, not an unlimited history.",
            "Live checks extrapolate the reader's full pre/post walk. No bounded distributed invalidation, CPU, placement, power or media service is demonstrated. Raw map estimates exclude allocator, file and path state."
        ]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_final_level_and_route_boundary() {
        assert_eq!(hierarchy(64), (1, 0));
        assert_eq!(hierarchy(65), (2, 2));
        assert_eq!(hierarchy(4097), (3, 67));
        assert_eq!(max_paid(999, 1000, 0), None);
        assert_eq!(max_paid(1001, 1000, 3), Some(333333));
        assert_eq!(max_paid(1003, 1000, 3), Some(1_000_000));
    }
}
