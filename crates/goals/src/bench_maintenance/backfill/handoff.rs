//! Replay the test worker's sidecar independently of the normal maintenance status.
use super::*;
use serde::Deserialize;
mod consistency;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    schema: String,
    store_id: StoreId,
    refresh: bool,
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    previous: u64,
    snapshot: u64,
    locked_head: u64,
    original_rows: u64,
    original_bytes: u64,
    refreshed: bool,
    installed_rows: u64,
    installed_bytes: u64,
    prepare_ns: u64,
    wait_ns: u64,
    select_ns: u64,
    install_ns: u64,
    hold_ns: u64,
}

impl Event {
    fn check(&self, refresh: bool, prior: u64, last: u64, head: u64) -> Result<()> {
        ensure(
            self.previous == prior
                && (last..=head).contains(&self.snapshot)
                && (self.snapshot..=head).contains(&self.locked_head)
                && self.snapshot > prior,
            "stale snapshot or coverage gap",
        )?;
        let due = refresh && self.locked_head > self.snapshot && self.locked_head - prior <= 16;
        // In this fixed workload even 16 maximum records fit the 8 MiB bound.
        let rows = (self.snapshot - prior).min(16);
        ensure(
            self.refreshed == due
                && self.original_rows == rows
                && self.installed_rows == if due { self.locked_head - prior } else { rows }
                && (1..=8 << 20).contains(&self.original_bytes)
                && (1..=8 << 20).contains(&self.installed_bytes)
                && if due {
                    self.installed_bytes > self.original_bytes
                } else {
                    self.installed_bytes == self.original_bytes
                },
            "wrong replacement, rows or decoded bytes",
        )?;
        let limit = LIMIT.as_nanos() as u64;
        ensure(
            self.prepare_ns <= limit
                && self.wait_ns <= limit
                && self.hold_ns <= limit
                && self.install_ns > 0
                && self
                    .select_ns
                    .checked_add(self.install_ns)
                    .is_some_and(|n| n <= self.hold_ns),
            "invalid writer clocks",
        )
    }
}

fn totals(events: &[Event], refresh: bool, head: u64, m: &Value) -> Result<Value> {
    ensure(
        (SEED..=SEED + 19_200).contains(&head) && (1..=24_000).contains(&events.len()),
        "invalid work denominator",
    )?;
    let mut through = PREFIX_INDEX;
    let mut last = SEED;
    for (i, e) in events.iter().enumerate() {
        e.check(refresh, through, last, head)?;
        through += e.installed_rows;
        last = e.locked_head;
        ensure(
            (through == last) == (i + 1 == events.len()),
            "missing or repeated handoff",
        )?;
    }
    let sum = |get: fn(&Event) -> u64| events.iter().map(get).sum::<u64>();
    let max = |get: fn(&Event) -> u64| events.iter().map(get).max().unwrap();
    let discarded =
        |get: fn(&Event) -> u64| events.iter().filter(|e| e.refreshed).map(get).sum::<u64>();
    let rows = sum(|e| e.installed_rows);
    let bytes = sum(|e| e.installed_bytes);
    let prepared = sum(|e| e.prepare_ns);
    let install = sum(|e| e.install_ns);
    let hold = sum(|e| e.hold_ns);
    ensure(
        m["text_batches"] == events.len()
            && m["text_transactions"] == rows
            && m["decoded_bytes"] == bytes
            && m["time_batches"] == 0
            && m["time_transactions"] == 0
            && m["max_batch_transactions"] == max(|e| e.installed_rows)
            && m["max_batch_bytes"] == max(|e| e.installed_bytes)
            && m["prepare_us"] == sum(|e| e.prepare_ns / 1000)
            && m["writer_us"].as_u64().is_some_and(|t| t <= install / 1000)
            && m["max_writer_us"]
                .as_u64()
                .is_some_and(|t| t <= max(|e| e.install_ns) / 1000)
            && m["head"] == head
            && m["text"]["through"] == head,
        "work trace differs from service counters",
    )?;
    let closing = events.last().unwrap();
    Ok(json!({
        "batches":events.len(),"installed_rows":rows,"installed_bytes":bytes,
        "analyzed_rows":sum(|e|e.original_rows)+discarded(|e|e.installed_rows),
        "analyzed_bytes":sum(|e|e.original_bytes)+discarded(|e|e.installed_bytes),
        "overtaken":events.iter().filter(|e|e.locked_head>e.snapshot).count(),
        "refreshes":discarded(|_|1),"discarded_rows":discarded(|e|e.original_rows),
        "discarded_bytes":discarded(|e|e.original_bytes),"discarded_prepare_ns":discarded(|e|e.prepare_ns),
        "outside_prepare_ns":prepared,"writer_wait_ns":sum(|e|e.wait_ns),"max_wait_ns":max(|e|e.wait_ns),
        "writer_hold_ns":hold,"max_hold_ns":max(|e|e.hold_ns),"install_ns":install,
        "refresh_select_ns":discarded(|e|e.select_ns),
        "closed_at":through,"closing_refreshed":closing.refreshed,
        "closing_rows":closing.installed_rows,"closing_hold_ns":closing.hold_ns,
        "closing_snapshot":closing.snapshot,"closing_select_ns":closing.select_ns
    }))
}

pub(super) fn work(
    path: &Path,
    pin: &str,
    arm: Arm,
    id: StoreId,
    report: &Value,
    samples: &[metrics::Sample],
) -> Result<Value> {
    let trace: Trace = replay::pinned(path, pin, 16 << 20)?;
    ensure(
        trace.schema == "qoredb-goals/handoff-work/v1"
            && trace.store_id == id
            && trace.refresh == (arm == Arm::Refresh)
            && matches!(arm, Arm::Refresh | Arm::Fast),
        "wrong handoff worker binding",
    )?;
    let head = report["audit"]["head"]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid("missing head".into()))?;
    let cost = totals(
        &trace.events,
        trace.refresh,
        head,
        &report["load"]["maintenance"],
    )?;
    consistency::watermarks(&trace.events, samples)?;
    Ok(cost)
}

pub(super) use consistency::pins;

fn number_in(v: &Value, key: &str) -> Result<u64> {
    v[key]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid(format!("missing handoff field {key}")))
}

pub(super) fn classify(
    result: &mut Value,
    searches: &[reads::Read],
    cost: &Value,
    load: &Value,
    read: &Value,
) -> Result<()> {
    let end = number_in(cost, "closed_at")?;
    let mut after = 0;
    let mut refused = 0;
    for p in searches.iter().filter(|p| p.cut != PREFIX_INDEX) {
        if p.cut > end {
            after += 1;
            ensure(
                p.path == "index" && p.coverage_before.is_some_and(|t| t >= p.cut),
                "lost post-handoff coverage",
            )?;
        } else if p.path.ends_with("_limit") {
            refused += 1;
        }
    }
    ensure(
        result["current_refusals"] == refused,
        "unaccounted rank refusal",
    )?;
    let pace = load["kept_up"] == true
        && load["queued_at_horizon"] == 0
        && number_in(load, "max_ack_gap_us")? <= 100_000;
    let lock = number_in(cost, "max_hold_ns")? <= 100_000_000;
    let probes = read["historical"]["all_available_in_window"] == true
        && read["point"]["all_available_in_window"] == true;
    let covered =
        result["coverage_confirmed"] == true && number_in(load, "last_active_head")? > end;
    result["kept_pace"] = json!(pace);
    result["hold_in_budget"] = json!(lock);
    result["baseline_reads_available"] = json!(probes);
    result["observed_online"] = json!(covered);
    result["joint_service"] =
        json!(pace && lock && covered && result["all_reads_available"] == true);
    result["scheduled_p99_us"] = load["caller"]["p99_us"].clone();
    result["work"] = cost.clone();
    result["after_handoff_queries"] = json!(after);
    result["initial_refusals"] = json!(refused);
    Ok(())
}

pub(super) fn compare(results: &[Value], plan: Plan) -> Result<Value> {
    let by_arm = |name: &str| {
        results
            .iter()
            .find(|v| v["arm"] == name)
            .ok_or_else(|| GoalError::Invalid(format!("missing {name} handoff arm")))
    };
    let control = by_arm("fast")?;
    let trial = by_arm("refresh")?;
    let delta = |k: &str| -> Result<i128> {
        Ok(i128::from(number_in(trial, k)?) - i128::from(number_in(control, k)?))
    };
    let p99 = delta("scheduled_p99_us")?;
    let pending = delta("outstanding")?;
    let fewer = delta("current_refusals")? < 0;
    let mut reasons = vec![];
    if plan.seconds != 32 {
        reasons.push("smoke_only");
    }
    if results.iter().any(|v| v["kept_pace"] != true) {
        reasons.push("arrival_or_writer_limit");
    }
    if results.iter().any(|v| v["hold_in_budget"] != true) {
        reasons.push("writer_hold");
    }
    if results
        .iter()
        .any(|v| v["baseline_reads_available"] != true)
    {
        reasons.push("point_or_historical");
    }
    if trial["work"]["closing_refreshed"] != true {
        reasons.push("not_exercised");
    }
    if trial["observed_online"] != true || trial["after_handoff_queries"] == 0 {
        reasons.push("no_sustained_handoff");
    }
    if !fewer {
        reasons.push("no_availability_gain");
    }
    if p99 > 10_000 {
        reasons.push("added_p99");
    }
    if pending > 8 {
        reasons.push("added_outstanding");
    }
    Ok(
        json!({"pattern":plan.pattern,"useful_handoff":reasons.is_empty(),"reasons":reasons,
        "scheduled_p99_delta_us":p99,"outstanding_delta":pending,
        "uninterrupted_reads":trial["all_reads_available"],"promotion":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn last() -> Event {
        Event {
            previous: 4095,
            snapshot: 4096,
            locked_head: 4100,
            original_rows: 1,
            original_bytes: 5000,
            refreshed: true,
            installed_rows: 5,
            installed_bytes: 55000,
            prepare_ns: 400,
            wait_ns: 200,
            select_ns: 300,
            install_ns: 700,
            hold_ns: 1100,
        }
    }
    #[test]
    fn cannot_bill_discarded_rows_as_progress_or_drop_exclusive_work() {
        let mut e = last();
        e.check(true, 4095, 4096, 5000).unwrap();
        assert!(e.check(false, 4095, 4096, 5000).is_err());
        assert!(e.check(true, 4094, 4096, 5000).is_err());
        e.installed_rows += 1;
        assert!(e.check(true, 4095, 4096, 5000).is_err());
        e = last();
        e.hold_ns = 999;
        assert!(e.check(true, 4095, 4096, 5000).is_err());
        e = last();
        e.locked_head = 4112;
        e.installed_rows = 17;
        assert!(e.check(true, 4095, 4096, 5000).is_err());
        e = last();
        e.installed_bytes = 8_388_609;
        assert!(e.check(true, 4095, 4096, 5000).is_err());
        e.select_ns = u64::MAX;
        e.installed_bytes = 55000;
        assert!(e.check(true, 4095, 4096, 5000).is_err());
    }
    #[test]
    fn serving_more_queries_is_not_the_same_as_uninterrupted_service() {
        let p = Plan {
            rate: 600,
            seconds: 32,
            pattern: Pattern::Wave,
            arms: Arms::Paired([Arm::Refresh, Arm::Fast]),
        };
        let mut trial = json!({"arm":"refresh","scheduled_p99_us":25000,"outstanding":12,
            "kept_pace":true,"hold_in_budget":true,"baseline_reads_available":true,
            "current_refusals":12,"observed_online":true,"work":{"closing_refreshed":true},
            "after_handoff_queries":5,"all_reads_available":false});
        let mut control = trial.clone();
        control["arm"] = json!("fast");
        control["current_refusals"] = json!(32);
        control["scheduled_p99_us"] = json!(15000);
        control["outstanding"] = json!(4);
        let check = |v: &Value| compare(&[v.clone(), control.clone()], p).unwrap();
        assert_eq!(check(&trial)["useful_handoff"], true);
        assert_eq!(check(&trial)["uninterrupted_reads"], false);
        for key in [
            "kept_pace",
            "observed_online",
            "hold_in_budget",
            "baseline_reads_available",
        ] {
            let mut bad = trial.clone();
            bad[key] = json!(false);
            assert_eq!(check(&bad)["useful_handoff"], false);
        }
        trial["scheduled_p99_us"] = json!(25001);
        trial["outstanding"] = json!(13);
        assert_eq!(
            check(&trial)["reasons"],
            json!(["added_p99", "added_outstanding"])
        );
    }
}
