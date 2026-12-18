use super::*;

pub(super) struct Headroom {
    pub watches: u128,
    pub instances: u128,
    pub files: u128,
    pub queue: u128,
    pub memory: u128,
    pub limits_fit: bool,
    pub memory_fit: bool,
    pub stage: u128,
}

impl Headroom {
    pub(super) fn new(row: &RowInfo, case: &CaseInfo, lanes: u128) -> Result<Self> {
        let watches = add(case.watches, mul(WATCHES_PER_LAYER, lanes)?)?;
        let instances = add(case.instances, mul(INSTANCES_PER_LAYER, lanes)?)?;
        let files = add(case.files, mul(FILES_PER_LAYER, lanes)?)?;
        let queue = ceil_div(watches, instances)?.max(MIN_QUEUE);
        let memory = add(
            case.memory,
            mul(u128::from(row.n), mul(LAYER_MEMORY, lanes)?)?,
        )?;
        let limits_fit = watches <= row.limits.watches
            && instances <= row.limits.instances
            && files <= row.limits.files
            && queue <= row.limits.queue;
        let stage = mul(
            mul(lanes, case.g)?,
            add(add(row.pack, row.key)?, STAGE_EXTRA)?,
        )?;
        Ok(Self {
            watches,
            instances,
            files,
            queue,
            memory,
            limits_fit,
            memory_fit: memory <= row.resident,
            stage,
        })
    }
    pub(super) fn fits(&self) -> bool {
        self.limits_fit && self.memory_fit
    }
}

fn minimum(q: u128, g: u128, total: u128, seconds: u128) -> Result<Option<u128>> {
    let groups = mul(seconds, BUDGET_NS)? / mul(g, total)?;
    if groups == 0 {
        return Ok(None);
    }
    let target = ceil_div(mul(q, seconds)?, g)?;
    let count = ceil_div(target, groups)?;
    require(
        mul(count, groups)? >= target && mul(sub(count, 1)?, groups)? < target,
        "overlap lane boundary",
    )?;
    Ok(Some(count))
}

pub(super) fn price(
    row: &RowInfo,
    case: &CaseInfo,
    q: u128,
    window: Window,
    lanes: u128,
) -> Result<Value> {
    let Some(urgent) = minimum(q, case.g, window.total_ns, URGENT_SECONDS)? else {
        return Ok(json!({"fit":false,"lanes":null}));
    };
    let week = minimum(q, case.g, window.total_ns, WEEKLY_SECONDS)?
        .ok_or_else(|| bad("missing weekly boundary"))?;
    let count = urgent.max(week).max(lanes);
    let h = Headroom::new(row, case, count)?;
    Ok(
        json!({"lanes":to_u64(count)?,"urgent":to_u64(urgent)?,"weekly":to_u64(week)?,
        "fit":h.fits(),"memory":to_u64(h.memory)?,"stage":to_u64(h.stage)?,
        "spare_cut_ns":to_u64(sub(BUDGET_NS/q,window.cut_ns)?)?}),
    )
}

#[test]
fn round_once_per_lane_not_after_summing_partial_groups() {
    assert_eq!(minimum(138, 64, 98_542_575, 900).unwrap(), Some(18));
    assert_eq!(minimum(138, 64, 98_542_575, 604800).unwrap(), Some(17));
    assert_eq!(minimum(138, 64, 11_250_000_000, 900).unwrap(), Some(1941));
    assert_eq!(minimum(138, 64, 11_250_000_001, 900).unwrap(), None);
}
