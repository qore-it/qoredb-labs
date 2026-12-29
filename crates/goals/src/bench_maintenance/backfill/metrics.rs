use super::{load::Ack, *};
use crate::bench_server::report::summarize;

pub(super) fn available(dir: &Path) -> Result<u64> {
    let fs = rustix::fs::statvfs(dir).map_err(|e| GoalError::Invalid(e.to_string()))?;
    Ok(fs.f_bavail.saturating_mul(fs.f_frsize))
}

fn memory(pid: u32) -> Result<(u64, u64)> {
    let status = fs::read_to_string(format!("/proc/{pid}/status"))?;
    let bytes = |key: &str| {
        status
            .lines()
            .find_map(|s| s.strip_prefix(key))
            .and_then(|v| v.trim().strip_suffix(" kB"))
            .and_then(|s| s.parse::<u64>().ok())
            .and_then(|n| n.checked_mul(1024))
            .ok_or_else(|| GoalError::Invalid(format!("missing {key}")))
    };
    Ok((bytes("VmRSS:")?, bytes("VmHWM:")?))
}

#[derive(Serialize, serde::Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    pub t: u64,
    pub head: u64,
    pub through: u64,
    pub due: u64,
    pub in_flight: u64,
    pub debt: u64,
    pub combined: u64,
    pub rss: u64,
    pub high_water: u64,
    pub raw: Value,
}

pub(super) fn observe(
    observer: &mut Connection,
    pid: u32,
    clock: &load::Clock,
    arm: Arm,
) -> Result<Sample> {
    let raw = observer.call(json!({"op":"maintenance"}))?;
    let t = micros(clock.start);
    let head = raw["head"]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid("missing head".into()))?;
    let through = raw["text"]["through"]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid("missing text coverage".into()))?;
    ensure(
        raw["store_id"] == json!(clock.id)
            && raw["options"] == json!(arm.policy())
            && (SEED..=SEED + clock.plan.count()).contains(&head)
            && (PREFIX_INDEX..=head).contains(&through)
            && raw["text"]["head"] == head
            && raw["text"]["complete"] == (head == through)
            && raw["text_pending"] == (head != through)
            && raw["time"]["through"] == head
            && raw["time_pending"] == false
            && raw["time"]["complete"] == true,
        "identity, index policy or watermark inconsistent",
    )?;
    ensure(
        arm != Arm::Covered || (head == through && raw["text_batches"] == 0),
        "offline control acquired debt",
    )?;
    let due = clock
        .plan
        .count()
        .min(((t + 1) * clock.plan.rate).div_ceil(1_000_000));
    let (rss, high_water) = memory(pid)?;
    ensure(high_water <= 8 << 30, "service exceeded 8 GiB RSS")?;
    let in_flight = (SEED + due).saturating_sub(head);
    let debt = head - through;
    Ok(Sample {
        t,
        head,
        through,
        due,
        in_flight,
        debt,
        combined: debt + in_flight,
        rss,
        high_water,
        raw,
    })
}

pub(super) fn record(samples: &mut Vec<Sample>, next: Sample) -> Result<()> {
    if let Some(prev) = samples.last() {
        ensure(
            next.head >= prev.head && next.through >= prev.through && next.t >= prev.t,
            "head, coverage or clock rewound",
        )?;
    }
    samples.push(next);
    Ok(())
}

fn coverage(samples: &[Sample], horizon: u64) -> Option<u64> {
    // Only evidence inside the scheduled interval counts. Require the complete
    // suffix to include another observed publication and reach the final 0.5 s.
    let active = samples.iter().filter(|s| s.t < horizon).collect::<Vec<_>>();
    let last = active.last()?;
    let first = active.iter().rev().take_while(|s| s.debt == 0).last()?;
    (first.t + 1_000_000 <= horizon && last.t + 500_000 >= horizon && first.head < last.head)
        .then_some(first.t)
}

pub(super) fn summarize_load(
    plan: Plan,
    arm: Arm,
    acks: &[Ack],
    samples: &[Sample],
) -> Result<Value> {
    ensure(acks.len() == plan.count() as usize, "incomplete ACK list")?;
    let h = plan.horizon();
    let mut end = acks.iter().map(|a| a.done).collect::<Vec<_>>();
    end.sort_unstable();
    let issued = acks.iter().filter(|a| a.issue <= h).count();
    let on_time = end.partition_point(|t| *t <= h);
    let last = *end.last().unwrap();
    let gap = std::iter::once(end[0])
        .chain(end.windows(2).map(|w| w[1] - w[0]))
        .max();
    let waits = acks.iter().map(|a| a.issue - a.due).collect::<Vec<_>>();
    let wire = acks.iter().map(|a| a.done - a.issue).collect::<Vec<_>>();
    let total = acks.iter().map(|a| a.done - a.due).collect::<Vec<_>>();
    let caller = summarize("scheduled_to_ack", &total);
    let sustained = on_time * 100 >= 99 * acks.len() && caller.p99_us <= 100_000;
    let active = coverage(samples, h);
    let covered = arm != Arm::Covered && active.is_some() && sustained;
    let sample = samples
        .iter()
        .rev()
        .find(|s| s.t < h)
        .ok_or_else(|| GoalError::Invalid("missing observations during load".into()))?;
    let start = &samples[0];
    let completed = samples.last().unwrap();
    Ok(
        json!({"offered":plan.count(),"issued_by_horizon":issued,"acknowledged_by_horizon":on_time,
        "queued_at_horizon":acks.len()-issued,"outstanding_at_horizon":acks.len()-on_time,
        "last_ack_us":last,"after_horizon_us":last.saturating_sub(h),"max_ack_gap_us":gap,
        "dispatch":summarize("scheduled_to_issue",&waits),"commit":summarize("issue_to_ack",&wire),
        "caller":caller,"kept_up":sustained,"covered_suffix_start_us":active,
        "online_catch_up":if arm==Arm::Covered{None}else{Some(covered)},
        "initial_debt":start.debt,"last_active_sample_us":sample.t,"last_active_head":sample.head,
        "last_active_debt":sample.debt,"last_active_combined_debt":sample.combined,
        "max_combined_debt":samples.iter().map(|s|s.combined).max(),
        "samples":samples.len(),"sampled_peak_rss_bytes":samples.iter().map(|s|s.rss).max(),
        "peak_rss_bytes":samples.iter().map(|s|s.high_water).max(),
        "maintenance":completed.raw}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tick(ms: u64, head: u64, debt: u64) -> Sample {
        Sample {
            t: ms * 1000,
            head,
            through: head - debt,
            due: head - SEED,
            in_flight: 0,
            debt,
            combined: debt,
            rss: 0,
            high_water: 0,
            raw: Value::Null,
        }
    }
    #[test]
    fn a_postload_drain_or_stopped_writer_is_not_online_catch_up() {
        let h = 3_000_000;
        let mut points = vec![tick(0, SEED, 100), tick(1000, 5200, 0), tick(2750, 6900, 0)];
        assert_eq!(coverage(&points, h), Some(1_000_000));
        points[2] = tick(2750, 5200, 0);
        assert_eq!(coverage(&points, h), None);
        points[2] = tick(2750, 6800, 1);
        points.push(tick(3000, 7000, 0));
        assert_eq!(coverage(&points, h), None);
        assert!(record(&mut points, tick(3300, 7001, 2)).is_err());
    }
    #[test]
    fn driver_queue_cannot_masquerade_as_index_catch_up() {
        let plan = Plan {
            rate: 600,
            seconds: 2,
            arms: [Arm::Default, Arm::Fast, Arm::Covered],
        };
        let mut events = (0..plan.count())
            .map(|i| {
                let due = i * 1_000_000 / 600;
                Ack {
                    slot: SEED + i,
                    sequence: SEED + i + 1,
                    due,
                    issue: due,
                    done: due + 500,
                }
            })
            .collect::<Vec<_>>();
        let samples = [tick(0, SEED, 64), tick(500, 4300, 0), tick(1800, 5000, 0)];
        let good = summarize_load(plan, Arm::Fast, &events, &samples).unwrap();
        assert_eq!(good["online_catch_up"], true);
        for event in &mut events[1100..] {
            event.issue += 200_000;
            event.done += 200_000;
        }
        let late = summarize_load(plan, Arm::Fast, &events, &samples).unwrap();
        assert_eq!(late["commit"]["p99_us"], 500);
        assert_eq!(late["caller"]["p99_us"], 200_500);
        assert_eq!(late["online_catch_up"], false);
    }
}
