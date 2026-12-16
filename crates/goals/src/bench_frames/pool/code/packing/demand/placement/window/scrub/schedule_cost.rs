//! Keep byte-rate sensitivity separate from a schedule with explicit release times.
use super::*;
use inspect::count;
const HEADER: u64 = 57;

struct Clock {
    logical: u64,
    scale: u64,
    audit: u64,
    repair: u64,
    capacity: u64,
    link: u64,
    fixed: u64,
}

fn overflow() -> GoalError {
    GoalError::Invalid("scrub rate overflow".into())
}

impl Clock {
    fn rate(&self, bytes: u64, seconds: u64) -> Result<u64> {
        ensure(
            seconds > 0 && self.logical > 0,
            "zero scrub time or payload",
        )?;
        let bytes = u128::from(self.scale) * u128::from(bytes);
        u64::try_from(bytes.div_ceil(u128::from(self.logical) * u128::from(seconds)))
            .map_err(|_| overflow())
    }

    fn sum(&self, rates: &[u64]) -> Result<u64> {
        rates
            .iter()
            .try_fold(self.fixed, |s, n| s.checked_add(*n).ok_or_else(overflow))
    }

    fn schedule(
        &self,
        c: &Config,
        prior: u64,
        rebuild: u64,
        recheck: u64,
        finish: u64,
        peak: u64,
    ) -> Result<Value> {
        let before = if prior == 0 {
            0
        } else {
            self.rate(prior, c.failure_at_s)?
        };
        let repair = self.rate(rebuild, self.repair)?;
        let link = self.rate(peak, self.repair)?;
        let start = c
            .failure_at_s
            .checked_add(self.repair.max(c.return_after_s))
            .ok_or_else(overflow)?;
        let left = self.audit.saturating_sub(start);
        let tail = if left == 0 {
            None
        } else {
            Some(self.rate(finish, left)?)
        };
        // A new independent pass over survivors can run before handback.
        let after_repair = self.audit.saturating_sub(
            c.failure_at_s
                .checked_add(self.repair)
                .ok_or_else(overflow)?,
        );
        let both = if after_repair == 0 {
            None
        } else {
            Some(self.rate(
                recheck.checked_add(finish).ok_or_else(overflow)?,
                after_repair,
            )?)
        };
        let high = tail
            .zip(both)
            .map(|(post, all)| self.sum(&[before.max(repair).max(post).max(all)]))
            .transpose()?;
        let available = self.capacity.saturating_sub(self.fixed);
        let needed = if available > 0 {
            let seconds = (u128::from(finish) * u128::from(self.scale))
                .div_ceil(u128::from(self.logical) * u128::from(available));
            u64::try_from(seconds).ok()
        } else {
            None
        };
        let latest = needed
            .and_then(|seconds| self.audit.checked_sub(seconds))
            .and_then(|at| at.checked_sub(c.failure_at_s))
            .filter(|&delay| {
                delay >= self.repair
                    && before.max(repair) <= available
                    && link <= self.link
                    && both.is_some_and(|n| n <= available)
            });
        Ok(
            json!({"prior_bps":before,"replacement_bps":repair,"repair_link_bps":link,
            "post_repair_seconds":after_repair,"post_repair_bps":both,
            "finish_start_s":start,"finish_seconds":left,"finish_bps":tail,"peak_shared_bps":high,
            "minimum_finish_seconds":needed,"latest_return_after_s":latest,
            "fits":high.is_some_and(|n|n<=self.capacity) && link<=self.link}),
        )
    }
}

fn metadata(n: u64, page: usize, route: u64) -> u64 {
    let pages = n.div_ceil(page as u64);
    n * oracle::PROOF + pages * (3 * route + 2 * HEADER) + pages.saturating_sub(1) * oracle::PROOF
}

pub(super) fn compare(
    c: &Config,
    s: &Study<'_>,
    run: &Observation,
    items: &[Object],
) -> Result<Value> {
    let v = &s.budget.values;
    let h = share(items);
    let n = items.len() as u64;
    let prior = c.checked as u64;
    let checked = share(&items[..c.checked]);
    let route = 268 + run.schedule.marker;
    let a = &run.assessment;
    let logical = s.sizes.logical();
    let mut clock = Clock {
        logical,
        scale: v.history_bytes,
        audit: v.audit_seconds,
        repair: v.repair_seconds,
        capacity: v.shared_bps,
        link: v.link_bps,
        fixed: 0,
    };
    let extra = count(&run.metadata, "audit_replay_bytes")?;
    clock.fixed = clock.sum(&[
        count(a, "movement_bps")?,
        count(a, "scan_bps")?,
        count(a, "point_bps")?,
        clock.rate(extra, clock.audit)?,
    ])?;
    let peak = peak(&run.schedule.loads);
    ensure(
        clock.rate(peak, clock.repair)? == count(a, "required_link_bps")?,
        "repair projection changed",
    )?;
    // Two full boundary reads on service open, plus the route and proof allowance.
    let cold = 2 * (items[0].bytes.div_ceil(2) + items[items.len() - 1].bytes.div_ceil(2))
        + 16 * route
        + 4 * oracle::PROOF;
    let pinned = n * (oracle::PROOF + HEADER) + 2 * route;
    let before = 4 * checked + metadata(prior, s.page, route);
    let separate_rebuild = 4 * h + metadata(n, s.page, route);
    let separate_scrub = 4 * (h - checked)
        + metadata(n - prior, s.page, route)
        + u64::from(prior != 0) * oracle::PROOF;
    let combined_rebuild = 4 * h + pinned + cold;
    let returned = 2 * h + pinned;
    let repeat = 3 * h + pinned + cold;
    let average = |rebuild, finish| {
        clock.sum(&[
            clock.rate(rebuild, clock.repair)?,
            clock.rate(before + finish, clock.audit)?,
        ])
    };
    let separate = average(separate_rebuild, separate_scrub)?;
    let joint = average(combined_rebuild, returned)?;
    let interrupted = average(combined_rebuild, returned + repeat)?;
    let off = clock.schedule(c, before, separate_rebuild, 0, separate_scrub, peak)?;
    let on = clock.schedule(c, before, combined_rebuild, 0, returned, peak)?;
    let split = clock.schedule(c, before, separate_rebuild, repeat, returned, peak)?;
    let restart = clock.schedule(c, before, combined_rebuild, repeat, returned, peak)?;
    let mut sensitivity = Vec::new();
    for i in 0..n {
        let k = share(&items[..i as usize]);
        let annual = metadata(i, s.page, route) + 4 * k + returned;
        let joint_rate = clock.sum(&[
            clock.rate(combined_rebuild, clock.repair)?,
            clock.rate(annual, clock.audit)?,
        ])?;
        sensitivity.push(
            json!({"prechecked_ranges":i,"unpaid_group_bytes":h-k,"combined_bps":joint_rate}),
        );
    }
    let fits_link = clock.rate(peak, clock.repair)? <= clock.link;
    let screen = |rate: u64| fits_link && rate <= clock.capacity;
    let margin = if on["fits"] == true {
        separate.saturating_sub(joint)
    } else {
        0
    };
    Ok(
        json!({"planning_only":true,"history_bytes":clock.scale,"logical_bytes":logical,
        "base_foreground_and_locator_bps":clock.fixed,"shared_limit_bps":clock.capacity,"link_limit_bps":clock.link,
        "prior_checked_piece_bytes":checked,"prior_physical_bytes":before,"cold_start_bytes":cold,
        "prefix_sensitivity_model_only":sensitivity,
        "phase_catalog_bytes":pinned,"separate_rebuild_bytes":separate_rebuild,"separate_audit_bytes":separate_scrub,
        "combined_rebuild_bytes":combined_rebuild,"return_bytes":returned,"restart_repeat_bytes":repeat,
        "original_bps":a["required_shared_bps"],"separate_bps":separate,"combined_bps":joint,
        "interrupted_bps":interrupted,"link_fits":fits_link,"equal_rate_separate_fits":screen(separate),
        "equal_rate_combined_fits":screen(joint),"equal_rate_interrupted_fits":screen(interrupted),
        "conditional_saving_bps":margin,"rescheduled_separate":off,"rescheduled_combined":on,
        "rescheduled_independent_split":split,"rescheduled_interrupted":restart}),
    )
}

// Even zero service time cannot overcome the per-range interval on one lane.
pub(super) fn cadence(c: &Config, s: &Study<'_>, observations: &[Value]) -> Result<Value> {
    let n = s.sizes.payload_bytes.len() as u64;
    let v = &s.budget.values;
    let projected =
        (u128::from(n) * u128::from(v.history_bytes)).div_ceil(u128::from(s.sizes.logical()));
    let stop = c
        .failure_at_s
        .checked_add(v.repair_seconds.max(c.return_after_s))
        .ok_or_else(overflow)?;
    let tail = v.audit_seconds.saturating_sub(stop);
    let channel = |phase: &str, seconds: u64| -> Result<Value> {
        let mut slowest = 0;
        for r in observations {
            let elapsed = count(&r["last"][phase], "work_us")?;
            slowest = slowest.max(elapsed.div_ceil(n));
        }
        let pause = c.interval_ms * 1000;
        let lanes = |us: u64| -> Result<Option<u64>> {
            if seconds == 0 {
                return Ok(None);
            }
            let at_start = u128::from(seconds) * 1_000_000 + u128::from(pause);
            let need = projected
                .checked_mul(u128::from(us))
                .ok_or_else(overflow)?
                .div_ceil(at_start);
            Ok(Some(u64::try_from(need).map_err(|_| overflow())?))
        };
        let floor = lanes(pause)?;
        Ok(json!({"seconds":seconds,"timer_lower_bound_lanes":floor,
            "one_lane_timer_possible":floor==Some(1),"slowest_observed_mean_us":slowest,
            "lanes_at_observed_mean_model_only":lanes(pause.checked_add(slowest).ok_or_else(overflow)?)?}))
    };
    Ok(
        json!({"projected_ranges":u64::try_from(projected).map_err(|_|overflow())?,
        "interval_ms":c.interval_ms,"repair":channel("work",v.repair_seconds)?,
        "return":channel("return_work",tail)?}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Clock {
        Clock {
            logical: 100,
            scale: 1000,
            audit: 30,
            repair: 7,
            capacity: 110,
            link: 20,
            fixed: 10,
        }
    }
    fn config() -> Config {
        Config {
            workers: None,
            policy: "window",
            reverse: false,
            interval_ms: 1,
            failure_at_s: 0,
            return_after_s: 7,
            checked: 0,
        }
    }

    #[test]
    fn no_unearned_credit_on_a_late_return_or_on_a_link_miss() {
        let clock = clock();
        let mut c = config();
        let price = |q: &Config, after, link| clock.schedule(q, 0, 70, 0, after, link).unwrap();
        assert_eq!(price(&c, 100, 14)["latest_return_after_s"], 20);
        assert_eq!(price(&c, 220, 14)["fits"], true);
        assert_eq!(price(&c, 220, 15)["fits"], false);
        assert!(price(&c, 100, 15)["latest_return_after_s"].is_null());
        c.return_after_s = 20;
        assert_eq!(price(&c, 200, 14)["fits"], false);
        assert_eq!(price(&c, 100, 14)["fits"], true);
        assert_eq!(
            clock.schedule(&c, 0, 70, 130, 100, 14).unwrap()["fits"],
            true
        );
        assert_eq!(
            clock.schedule(&c, 0, 70, 131, 100, 14).unwrap()["fits"],
            false
        );
        c.failure_at_s = 10;
        let failed = price(&c, 1, 1);
        assert_eq!(failed["fits"], false);
        assert!(failed["finish_bps"].is_null());
    }

    #[test]
    fn previously_spent_and_overflowing_work_cannot_disappear() {
        let mut c = config();
        c.failure_at_s = 1;
        let clock = clock();
        assert_eq!(clock.schedule(&c, 11, 4, 0, 10, 3).unwrap()["fits"], false);
        assert!(clock.rate(1, 0).is_err());
        assert!(clock.sum(&[u64::MAX]).is_err());
        assert_eq!(metadata(0, 16, 440), 0);
        assert_eq!(metadata(17, 16, 440), 18 * 332 + 6 * 440 + 4 * HEADER);
        assert_eq!(clock.rate(1, 3).unwrap(), 4);
    }
}
