use super::*;
use qoredb_goals::order::sector::projection;

const PPM: u128 = 1_000_000;

fn first(mut fits: impl FnMut(u128) -> Result<bool>) -> Result<Option<u128>> {
    if !fits(PPM)? {
        return Ok(None);
    }
    let (mut lo, mut hi) = (0, PPM);
    while lo < hi {
        let m = lo + (hi - lo) / 2;
        if fits(m)? {
            hi = m;
        } else {
            lo = m + 1;
        }
    }
    require(
        fits(lo)? && (lo == 0 || !fits(lo - 1)?),
        "incorrect route break-even",
    )?;
    Ok(Some(lo))
}

struct Mix {
    original: u128,
    compact: u128,
}

impl Price<'_> {
    fn projected_pass(&self, mix: &Mix, old: &Pass, new: &projection::Pass) -> Result<Value> {
        let q = self.plan.point_bps.div_ceil(472);
        let hits = new.hits as u128;
        require(
            hits > 0
                && old.hits == new.hits
                && old.width == new.width
                && old.probe == new.probe
                && old.bill.routes >= new.routes
                && new.data.iter().sum::<u64>() == new.hits as u64,
            "invalid projection inputs",
        )?;
        let requests = (q * new.requests as u128).div_ceil(hits);
        let guarded = new.width as u128 + 64;
        let body = (q * guarded * self.pl.factor_num()?).div_ceil(self.pl.n);
        let key = |r: u64| (q * guarded * u128::from(r)).div_ceil(hits);
        let previous = key(old.bill.routes);
        let route = key(new.routes);
        let original = self.evaluate(body + previous, 0)?;
        let now = self.evaluate(body + route, 0)?;
        let page = self.evaluate(body + route + requests * 4160, 0)?;
        let restart = self.evaluate(body + route + requests * self.reload, 0)?;
        let fits = now["fits"] == true && mix.compact <= self.plan.resident_bytes;
        let caps = screens::capacities(self.plan, self.pb, PPM).values;
        let minimum = first(|part| {
            let bytes = (mix.original * (PPM - part) + mix.compact * part).div_ceil(PPM);
            let paid = (previous * (PPM - part) + route * part).div_ceil(PPM);
            let ev = routing::evaluate(&self.cost, &self.repair, self.pl, body + paid)?;
            Ok(bytes <= self.plan.resident_bytes
                && ev.demands.iter().zip(caps).all(|(&x, b)| x <= b))
        })?;
        require(minimum.is_some() == fits, "inconsistent route screen")?;
        Ok(
            json!({"mode":new.probe,"width":new.width,"requests_s":requests,"body_bps":body,
            "before_routes_bps":previous,"routes_bps":route,"original":original,"current":now,
            "extra_page":page,"reacquire":restart,"minimum_folded_ppm":minimum,
            "one_worker_ppm":(q*u128::from(new.read_ns)).div_ceil(1000*hits),
            "resource_fit":fits,"joint_device":fits && self.clock,"joint_probe":fits && self.probe}),
        )
    }

    pub(super) fn projected(
        &self,
        m: &Measured<'_>,
        index: &Index,
        generations: u128,
        stamps: u128,
        selections: u128,
    ) -> Result<Value> {
        let old = &m.arm.acquisitions[0];
        require(
            index.shape == m.arm.shape
                && index.k == m.arm.k
                && index.missing == 0
                && old.passes.len() == index.passes.len(),
            "wrong projection pairing",
        )?;
        let mix = Mix {
            original: stamps + selections,
            compact: stamps
                + generations * (index.description.len() as u128 + model::ROOT_ROUTE_BYTES),
        };
        let passes = old
            .passes
            .iter()
            .zip(&index.passes)
            .map(|(a, b)| self.projected_pass(&mix, a, b))
            .collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"shape":index.shape,"k":self.pl.k,"pb":self.pb,"n":self.pl.n,
            "generations":generations,"resident_before":mix.original,"resident_bytes":mix.compact,
            "resident_budget":self.plan.resident_bytes,"stamp_bytes":stamps,"resident_fit":mix.compact<=self.plan.resident_bytes,
            "budget_ns":screens::shape_budget(index.shape),"inventory":self.base.total_stored_inventory,
            "audit_bps":self.base.audit,"credit_bps":0,"restore_bps":self.base.hot_repair+self.repair.writes,
            "ingress_bps":self.repair.ingress,"restore_io_bps":self.repair.target_repair_io,
            "reload_guarded_bytes":self.reload,"pool_capacity":screens::capacities(self.plan,self.pb,PPM).values[0],
            "passes":passes}),
        )
    }
}

#[test]
fn last_usable_and_first_unusable_mixes_are_not_confused() {
    for threshold in [0, 1, 559610, 1_000_000, 1_000_001] {
        assert_eq!(
            first(|p| Ok(p >= threshold)).unwrap(),
            (threshold <= PPM).then_some(threshold)
        );
    }
}
