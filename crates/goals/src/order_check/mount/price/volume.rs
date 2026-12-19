//! Compare the same guarded service with one owner for eight checked generations.
use super::{
    model::{Base, Kind, Placement},
    plan::Plan,
    *,
};
use qoredb_goals::order::sector::volume::{GROUP, History, Sweep};
pub(in crate::order_check) mod admit;
pub(in crate::order_check) mod columns;
pub(in crate::order_check) mod custody;
pub(in crate::order_check) mod fence;
pub(in crate::order_check) mod overlap;
pub(in crate::order_check) mod pair;
pub(in crate::order_check) mod readback;
pub(in crate::order_check) mod retire;

pub(in crate::order_check) struct Volume<'a> {
    pub history: &'a History,
    pub pack: u128,
    pub keys: u128,
    pub root: u128,
    pub versions: u128,
}

struct Ledger<'a> {
    plan: &'a Plan,
    pl: Placement,
    pb: u128,
    cost: routing::CostBase,
    repair: routing::Repair,
    reload: u128,
    memory: u128,
    limit: u128,
    budget: u64,
    device: u64,
}

impl Ledger<'_> {
    fn bill(&self, s: &Sweep, bytes: u128) -> Result<Value> {
        self.access(s.work, s.width, &s.charge, s.elapsed_ns, bytes)
    }

    fn access(
        &self,
        work: qoredb_goals::order::sector::volume::Work,
        width: usize,
        charge: &qoredb_goals::order::sector::volume::Charge,
        elapsed_ns: u64,
        bytes: u128,
    ) -> Result<Value> {
        let p = self.plan;
        let q = p.point_bps.div_ceil(472);
        let hits = u128::from(charge.hits);
        require(
            hits > 0 && charge.data.iter().sum::<u64>() == charge.hits,
            "nonhealthy directory price",
        )?;
        let requests = (q * u128::from(charge.requests)).div_ceil(hits);
        let guarded = width as u128 + 64;
        let body = (q * guarded * self.pl.factor_num()?).div_ceil(self.pl.n);
        let routes = (q * guarded * u128::from(charge.keys)).div_ceil(hits);
        let at = |point| routing::evaluate(&self.cost, &self.repair, self.pl, point);
        let current = at(body + routes)?;
        let screen = screens::screens(&current, p, self.pb)?;
        let cap = screens::capacities(p, self.pb, 1_000_000).values;
        let fits = |extra: u128| -> Result<bool> {
            let ev = at(body + routes + extra)?;
            Ok(ev.demands.iter().zip(cap).all(|(&x, c)| x <= c))
        };
        let now = screen.resource_fit && bytes <= self.memory;
        let paged = at(body + routes + requests * 4160)?;
        let available = if now {
            let margin = cap[0] - current.pool;
            let source = (cap[1] - self.cost.source_base) * self.pl.donors()
                - self.cost.shared_read
                - current.queries;
            let room = margin.min(source);
            require(fits(room)? && !fits(room + 1)?, "wrong outer allowance")?;
            Some(room)
        } else {
            None
        };
        let affordable = |unit: u128| available.map(|room| room * 1_000_000 / (requests * unit));
        let unpriced = (q * u128::from(charge.visits)).div_ceil(hits);
        Ok(
            json!({"mode":work,"width":width,"requests_s":requests,"visits_s":unpriced,
            "body_bps":body,"route_bps":routes,"pool":current.pool,"source":current.source,
            "failed":screen.failed,"traffic_fit":screen.resource_fit,"provision_ppm":screen.min_ppm,
            "resource_fit":now,"joint_device":now && self.device<=self.budget,
            "joint_probe":now && p.probe_ns<=u128::from(self.budget),
            "extra_bps":available,"max_extra_512_ppm":affordable(576),"max_extra_page_ppm":affordable(4160),
            "one_more_page_pool":paged.pool,"one_more_page_fit":bytes<=self.memory && fits(requests*4160)?,
            "reload_ppm":affordable(self.reload),
            "one_worker_ppm":(q*u128::from(elapsed_ns)).div_ceil(1000*hits),
            "resident_fit":bytes<=self.memory,"max_map_bytes_per_volume":self.limit}),
        )
    }
}

fn row(v: &Volume<'_>, p: &Plan, pl: Placement, pb: u128, h: &Input, device: u64) -> Result<Value> {
    let useful = v.versions * 472;
    require(
        useful == u128::from(h.useful) * 64 * GROUP as u128,
        "wrong guarded useful density",
    )?;
    let book = v.keys + v.root.next_multiple_of(4096);
    let mut base = Base::with_cold(h, p, pl, pb, Some((useful, v.pack, book)))?;
    base.reserve_first_unit()?;
    let repair = routing::repair(&base, pl)?;
    let cost = routing::cost_base(&base, &repair, p, pl)?;
    let volumes = (base.cold_seconds * p.payload_bps).div_ceil(useful);
    let reload = (5 * v.pack + book) * 4160 / 4096;
    let renew = 3 * (5 * v.pack + 3 * book);
    let budget = screens::shape_budget(h.shape);
    let price = Ledger {
        plan: p,
        pl,
        pb,
        cost,
        repair,
        reload,
        memory: p.resident_bytes,
        limit: p.resident_bytes / volumes,
        budget,
        device,
    };
    let stamps = 8 * 88 + model::ROOT_ROUTE_BYTES;
    let mut paths = vec![];
    for open in &v.history.opens[..2] {
        require(open.missing == 0, "missing role in healthy control")?;
        let map = open.directory.len() as u128;
        let occupied = (stamps + map) * volumes;
        let ungrouped = (GROUP as u128 * stamps + map) * volumes;
        let passes = open
            .sweeps
            .iter()
            .map(|s| price.bill(s, occupied))
            .collect::<Result<Vec<_>>>()?;
        let all = |field: &str| {
            passes
                .iter()
                .filter(|s| s["width"] == 512)
                .all(|s| s[field] == true)
        };
        paths.push(json!({"patches":open.patches,"directory":map,"resident":occupied,"single_owner_per_generation":ungrouped,
            "room_per_volume":price.limit.saturating_sub(stamps+map),"one_owner_fit":ungrouped<=p.resident_bytes,
            "modes_fit_512":all("resource_fit"),"probe_512":all("joint_probe"),"device_512":all("joint_device"),
            "passes":passes}));
    }
    let rep = &price.repair;
    let empty = routing::evaluate(&price.cost, rep, pl, 0)?;
    Ok(
        json!({"dense":v.history.dense,"pb":pb,"n":pl.n,"k":pl.k,"volumes":volumes,"paths":paths,
        "no_points":empty.pool,"pool_capacity":screens::capacities(p,pb,1_000_000).values[0],
        "inventory":base.total_stored_inventory,"cold_archive_bps":base.cold_total_rate,
        "audit_bps":base.audit,"audit_credit_bps":0,"budget_ns":budget,
        "restore_bps":base.hot_repair+rep.writes,"target_bps":rep.target,"restore_io_bps":rep.target_repair_io,
        "ingress_bps":rep.ingress,"fast_bps":rep.fast_link,"slow_bps":rep.slow_link,
        "reload_guarded_bytes":reload,"all_reloads_guarded_bytes":volumes*reload,
        "renewal_bytes":renew,"renewals_day_in_erase_allowance":2*base.erasure_daily/renew,
        "resident_budget":p.resident_bytes}),
    )
}

fn guarded_input(prior: &Value) -> Result<Input> {
    let control = prior["capacity"]["inputs"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["shape"] == "Guarded"))
        .ok_or_else(|| bad("missing guarded hot source"))?;
    let field = |s| crate::order_check::number(control, s);
    Ok(Input {
        shape: Shape::Guarded,
        useful: field("useful")?,
        bytes: field("bytes")?,
        hits: field("hits")?,
        pages: field("pages")?,
    })
}

pub(in crate::order_check) fn compare(cases: &[Volume<'_>], prior: &Value) -> Result<Value> {
    let p = plan::load(FRONTIER_PLAN)?;
    let device = crate::order_check::number(prior, "device_ns")?;
    let h = guarded_input(prior)?;
    let mut rows = vec![];
    for v in cases {
        for pl in Placement::all()
            .into_iter()
            .filter(|v| v.kind == Kind::Shared && v.k == 3)
        {
            for pb in plan::SIZES {
                rows.push(row(v, &p, pl, pb, &h, device)?);
            }
        }
    }
    Ok(
        json!({"rows":rows,"device_ns":device,"frontier_sha256":plan::PIN,
        "assumptions":[
            "Uniform placements and conditional transfer service as in D051. Preserve guarded hot charges, full audit and all urgent recovery. No physical credit.",
            "One 66 B address and eight 88 B stamps per volume plus actual descriptor lengths, excluding paths, files and kernel state. Ungrouped varies ownership memory only.",
            "200 MB/s of positive 472 B hits; pay observed misses and per-segment route reads. A missing lane uses k surviving fragments.",
            "Outer read allowances are ceilings at this price, not a working global index. Parts per million can exceed one full read per request. CPU, kernel resources, power loss and placement are not qualified."
        ]}),
    )
}
