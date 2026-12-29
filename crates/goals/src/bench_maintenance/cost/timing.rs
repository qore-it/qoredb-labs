//! Replay schedule, per-client order and publication feasibility independently.
use super::*;

pub(super) struct Metrics {
    pub acknowledged: u64,
    pub unissued: u64,
    pub outstanding: u64,
    pub due_during_hold: usize,
    pub issued_during_hold: usize,
    pub first_ack: u64,
    pub max_ack_gap: u64,
    pub last_ack: u64,
    pub queue_p99: u64,
    pub issue_p99: u64,
    pub scheduled_p99: u64,
    pub reasons: Vec<&'static str>,
}

pub(super) fn check_timed(arm: &Arm, facts: &Facts) -> Result<Metrics> {
    let metrics = calculate(arm, 0, facts.min_done_ns)?;
    ensure(metrics.issued_during_hold > 0, "no overlapping offer")?;
    Ok(metrics)
}

// The reuse trial starts arrivals at the racing ACK, before acquisition.
pub(super) fn schedule(arm: &Arm, lock_ns: u64) -> Result<Metrics> {
    let e = &arm.event;
    ensure(
        arm.acks.len() == SLOTS
            && lock_ns <= MAX_NS
            && e.hold_ns <= MAX_NS - lock_ns
            && e.select_ns <= e.hold_ns
            && e.install_ns <= e.hold_ns - e.select_ns,
        "invalid post-ACK interval",
    )?;
    calculate(arm, lock_ns, lock_ns + e.select_ns + e.install_ns)
}

fn calculate(arm: &Arm, lock_ns: u64, installed_ns: u64) -> Result<Metrics> {
    let mut ordered: Vec<_> = arm.acks.iter().collect();
    ordered.sort_unstable_by_key(|a| a.slot);
    for (i, ack) in ordered.iter().enumerate() {
        let due = i as u64 * 1_000_000_000 / 600;
        ensure(
            ack.slot == i as u64 && ack.due_ns == due,
            "missing or shifted ACK slot",
        )?;
        ensure(
            due <= ack.issue_ns && ack.issue_ns <= ack.done_ns && ack.done_ns <= MAX_NS,
            "invalid ACK clocks",
        )?;
        if i >= LANES {
            let prev = ordered[i - LANES];
            ensure(
                prev.done_ns <= ack.issue_ns && prev.sequence < ack.sequence,
                "lane overlapped or regressed",
            )?;
        }
    }
    // Notifications need not be in publication order. All earlier positions
    // must have been issued by the time a later position was acknowledged.
    ordered.sort_unstable_by_key(|a| a.sequence);
    // Unlock can race the final timestamp, so use the end of installation.
    let mut floor = 0;
    for (i, ack) in ordered.iter().enumerate() {
        ensure(
            ack.sequence == 4 + i as u64,
            "missing or repeated publication",
        )?;
        if ack.sequence <= arm.event.locked_head {
            ensure(
                ack.issue_ns <= lock_ns,
                "locked head includes unissued position",
            )?;
        } else {
            floor = floor.max(installed_ns);
        }
        floor = floor.max(ack.issue_ns);
        ensure(ack.done_ns >= floor, "ACK before publication was possible")?;
    }
    let count =
        |predicate: fn(&Ack) -> bool| arm.acks.iter().filter(|a| predicate(a)).count() as u64;
    let acknowledged = count(|a| a.done_ns <= HORIZON_NS);
    let unissued = count(|a| a.issue_ns > HORIZON_NS);
    let outstanding = SLOTS as u64 - acknowledged;
    let hold = arm.event.hold_ns;
    let held = lock_ns..lock_ns + hold;
    let issued_during_hold = arm
        .acks
        .iter()
        .filter(|a| held.contains(&a.issue_ns))
        .count();
    let due_during_hold = arm.acks.iter().filter(|a| held.contains(&a.due_ns)).count();
    let p99 = |duration: fn(&Ack) -> u64| {
        let mut values = arm.acks.iter().map(duration).collect::<Vec<_>>();
        values.sort_unstable();
        values[(99 * SLOTS).div_ceil(100) - 1]
    };
    let queue_p99 = p99(|a| a.issue_ns - a.due_ns);
    let issue_p99 = p99(|a| a.done_ns - a.issue_ns);
    let scheduled_p99 = p99(|a| a.done_ns - a.due_ns);
    ordered.sort_unstable_by_key(|a| a.done_ns);
    let first_ack = ordered[0].done_ns;
    let last_ack = ordered[SLOTS - 1].done_ns;
    let max_ack_gap = ordered
        .windows(2)
        .map(|p| p[1].done_ns - p[0].done_ns)
        .fold(first_ack, u64::max);
    let reasons = [
        (
            acknowledged * 100 < 99 * SLOTS as u64,
            "acknowledged_by_horizon",
        ),
        (unissued > 0, "unissued_slot_at_horizon"),
        (scheduled_p99 > LIMIT_NS, "scheduled_p99"),
        (max_ack_gap > LIMIT_NS, "max_ack_gap"),
        (hold > LIMIT_NS, "writer_hold"),
    ]
    .into_iter()
    .filter_map(|(bad, name)| bad.then_some(name))
    .collect();
    Ok(Metrics {
        acknowledged,
        unissued,
        outstanding,
        due_during_hold,
        issued_during_hold,
        first_ack,
        max_ack_gap,
        last_ack,
        queue_p99,
        issue_p99,
        scheduled_p99,
        reasons,
    })
}
