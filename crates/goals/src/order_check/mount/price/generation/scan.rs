use super::*;

struct Cost {
    passes: u128,
    read: u128,
    credit: u128,
}

impl Price<'_> {
    fn scan(&self, wanted: u128) -> Result<Cost> {
        require(wanted > 0, "scan needs requested values")?;
        let units = (COHORTS / self.input.cohorts) as u128;
        let requests = self.p.point_bps.div_ceil(472);
        let passes = requests.div_ceil(wanted);
        let all = u128::from(self.input.fragment) * self.pl.shards();
        // Reserve the full set even if two sources are temporarily unavailable.
        let reads = (all / 4096 + u128::from(self.input.root) / 4096 + 3 * units) * 4160;
        let read = (passes * reads).div_ceil(units);
        let logical = u128::from(self.input.hits) * 472;
        let complete = (self.base.cold_seconds * self.p.payload_bps / logical)
            .min(passes * self.p.audit_seconds / units);
        let credit = all * complete * (self.pl.n - 2) / (self.p.audit_seconds * self.pl.n);
        Ok(Cost {
            passes,
            read,
            credit,
        })
    }
}

fn first_fitting(hits: u128, mut fits: impl FnMut(u128) -> Result<bool>) -> Result<Option<u128>> {
    require(hits > 0, "no committed versions")?;
    if !fits(hits)? {
        return Ok(None);
    }
    let mut lo = 0;
    let mut hi = hits;
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if fits(mid)? {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    require(
        fits(hi)? && (hi == 1 || !fits(hi - 1)?),
        "unstable scan threshold",
    )?;
    Ok(Some(hi))
}

pub(super) fn evaluate(c: &Price<'_>, again: u64, device: u64, budget: u64) -> Result<Value> {
    let units = (COHORTS / c.input.cohorts) as u128;
    let hits = u128::from(c.input.hits) / units;
    let cost = c.scan(hits)?;
    let (separate, s0) = c.eval(cost.read, 0)?;
    let (shared, s1) = c.eval(cost.read, cost.credit)?;
    let (refetch, s2) = c.eval(cost.read + u128::from(again), cost.credit)?;
    let threshold = first_fitting(hits, |h| {
        let b = c.scan(h)?;
        Ok(c.eval(b.read, b.credit)?.1.resource_fit)
    })?;
    let physical = cost.read * 4096 / 4160;
    require(cost.credit <= physical, "scan credited more than it read")?;
    Ok(
        json!({"versions":hits,"passes_per_s":cost.passes,"read_bps":cost.read,"credit_bps":cost.credit,
        "separate_pool":separate,"shared_pool":shared,"refetch_pool":refetch,
        "separate_fit":s0.resource_fit,"shared_fit":s1.resource_fit,"refetch_fit":s2.resource_fit,
        "min_versions":threshold,"min_ppm":threshold.map(|t|(t*1_000_000).div_ceil(hits)),
        "joint_probe":s1.resource_fit && c.p.probe_ns<=u128::from(budget),
        "joint_device":s1.resource_fit && device<=budget}),
    )
}

#[test]
fn first_supported_scan_checks_the_neighbor() {
    assert!(first_fitting(0, |_| Ok(true)).is_err());
    for n in 1..=33 {
        let got = first_fitting(32, |i| Ok(i >= n)).unwrap();
        assert_eq!(got, (n <= 32).then_some(n));
    }
}
