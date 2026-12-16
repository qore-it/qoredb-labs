//! Worker-set counts price one measured batch policy, not parallel speedup on a cluster.
use super::*;

fn narrow(n: u128) -> Result<u64> {
    u64::try_from(n).map_err(|_| GoalError::Invalid("extent budget overflow".into()))
}

fn capacity(logical: u64, scale: u64, seconds: u64, total_us: u64) -> Result<u64> {
    ensure(
        logical > 0 && seconds > 0,
        "missing extent throughput denominator",
    )?;
    let demand = u128::from(scale) * u128::from(total_us);
    let window = u128::from(seconds) * 800_000;
    narrow(demand.div_ceil(u128::from(logical)).div_ceil(window))
}

pub(super) fn price(
    study: &Study<'_>,
    r: &Observation,
    interval_ms: u64,
    turns: u64,
    lanes: u64,
    rows: &[Value],
) -> Result<Value> {
    let v = &study.budget.values;
    let logical = study.sizes.logical();
    let value = |n: &Value| {
        n.as_u64()
            .ok_or_else(|| GoalError::Invalid("missing measured extent cost".into()))
    };
    let rate = |n: u64, s: u64| {
        narrow(
            (u128::from(n) * u128::from(v.history_bytes))
                .div_ceil(u128::from(logical) * u128::from(s)),
        )
    };
    let busy = rows
        .iter()
        .map(|row| value(&row["workers"]["repair"]["scrub_us"]))
        .collect::<Result<Vec<_>>>()?;
    let mean = narrow(
        busy.iter()
            .map(|&n| u128::from(n))
            .sum::<u128>()
            .div_ceil(busy.len() as u128),
    )?;
    let worst = *busy.iter().max().expect("twelve repairs");
    let pause = turns * interval_ms * 1000;
    let sets = |service: u64| {
        capacity(
            logical,
            v.history_bytes,
            v.repair_seconds,
            pause
                .checked_add(service)
                .ok_or_else(|| GoalError::Invalid("cadence overflow".into()))?,
        )
    };
    let avg = sets(mean)?;
    let extra = if r.extent.is_some() { 76 } else { 0 };
    let route = 268 + value(&r.metadata["retained_bytes"])?;
    let first = r.schedule.lengths[0].div_ceil(2);
    let last = r.schedule.lengths.last().expect("nonempty").div_ceil(2);
    let cold = 2 * (first + last) + 16 * route + 4 * (oracle::PROOF + extra);
    let h = value(&r.row["coded_bytes"])? / 4;
    let catalog = (oracle::PROOF + extra) * r.inventory.ranges + 57 * turns + 2 * route;
    let repair = 4 * h + cold + catalog;
    let returning = 2 * h + catalog;
    let a = &r.assessment;
    let foreground = value(&a["movement_bps"])? + value(&a["scan_bps"])? + value(&a["point_bps"])?;
    let renewal = value(&r.metadata["audit_replay_bytes"])?;
    let replacement = rate(repair, v.repair_seconds)?;
    let combined = narrow(
        u128::from(foreground)
            + u128::from(replacement)
            + u128::from(rate(returning + renewal, v.audit_seconds)?),
    )?;
    let independent = value(&a["required_shared_bps"])?;
    let link = value(&a["required_link_bps"])?;
    let fits = |required: u64| {
        u128::from(required) * 5 <= u128::from(v.shared_bps) * 4
            && u128::from(link) * 5 <= u128::from(v.link_bps) * 4
    };
    let remaining = v.audit_seconds.saturating_sub(v.repair_seconds);
    let phase = if remaining == 0 {
        None
    } else {
        let after = rate(returning, remaining)?;
        Some(narrow(
            u128::from(foreground)
                + u128::from(replacement.max(after))
                + u128::from(rate(renewal, v.audit_seconds)?),
        )?)
    };
    Ok(
        json!({"planning_only":true,"utilization_percent":80,"logical_bytes":logical,"history_bytes":v.history_bytes,
        "timer_us_per_repeated_sample":pause,"mean_repair_busy_us":mean,"slowest_repair_busy_us":worst,
        "timer_only_sets":sets(0)?,"observed_mean_sets":avg,"observed_slowest_sets":sets(worst)?,
        "observed_mean_lanes":narrow(u128::from(avg)*u128::from(lanes))?,
        "cold_open_bytes":cold,"catalog_bytes_per_sweep":catalog,"repair_sample_bytes":repair,"return_sample_bytes":returning,
        "independent_shared_bps":independent,"combined_shared_bps":combined,"rescheduled_shared_bps":phase,
        "link_bps":link,"independent_with_headroom":fits(independent),"combined_with_headroom":fits(combined),
        "rescheduled_with_headroom":phase.is_some_and(fits),
        "single_set_meets_repair_cadence":avg<=1}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_wakeups_have_equal_timer_floors() {
        let n = |turns: u64| capacity(368640, 2_000_000_000_000_000, 604800, 2000 * turns).unwrap();
        assert_eq!((n(64), n(2), n(1)), (1436, 45, 23));
        assert!(capacity(1, u64::MAX, 1, u64::MAX).is_err());
        assert!(capacity(1, 100, 0, 4).is_err());
    }
}
