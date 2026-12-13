//! Check timer choices by revealing jobs in readiness-event order.
use super::trace::jobs;
use qoredb_goals::envelope::{Plan, Schedule, Wave};

fn finish(p: &Plan, before: [usize; 2], after: [usize; 2], now: u64) -> (u64, u64) {
    let serial: u64 = jobs(p, before, after).map(|j| j.serial_ns).sum();
    let due = jobs(p, before, after).map(|j| j.by_ns).min().unwrap();
    let end = now + ((p.probe_ns + serial) * 5).div_ceil(4);
    (end, due)
}

pub(super) fn simulate(p: &Plan, timer: u64, limited: bool) -> Option<Schedule> {
    let mut events = vec![];
    let mut demand = vec![];
    for (i, lane) in p.lanes.iter().enumerate() {
        for (n, j) in lane.iter().enumerate() {
            events.push((j.ready_ns, i, n));
            demand.push((j.at_ns, j.held_bytes));
        }
    }
    events.sort_unstable_by(|a, b| b.cmp(a));
    demand.sort_unstable_by(|a, b| b.cmp(a));
    let mut arrived = 0;
    let mut freed = 0;
    let mut now = 0;
    let mut before = [0; 2];
    let mut visible = p.lanes.each_ref().map(|v| vec![false; v.len()]);
    let mut log = Schedule {
        step_ns: p.probe_ns,
        end_ns: 0,
        peak_bytes: 0,
        waves: vec![],
    };
    let mut expiry = None;
    while before != p.lanes.each_ref().map(Vec::len) {
        while events.last().is_some_and(|x| x.0 <= now) {
            let (_, lane, n) = events.pop().unwrap();
            visible[lane][n] = true;
        }
        let mut after = before;
        let mut stop = false;
        let mut count = 0;
        while count < 8 {
            let mut heads = vec![];
            let hot = jobs(p, before, after).any(|j| j.hot);
            let full_cost = limited && jobs(p, before, after).any(|j| j.serial_ns > p.probe_ns);
            let mut blocked = false;
            for lane in 0..2 {
                if visible[lane].get(after[lane]) != Some(&true) {
                    continue;
                }
                let j = p.lanes[lane][after[lane]];
                if (j.hot && hot)
                    || j.after_other as usize > before[1 - lane]
                    || (full_cost && j.serial_ns > p.probe_ns)
                {
                    blocked = true;
                } else {
                    heads.push((j.by_ns, 1 - lane));
                }
            }
            heads.sort_unstable();
            let Some(&(_, reverse)) = heads.first() else {
                stop = blocked;
                break;
            };
            after[1 - reverse] += 1;
            let (end, due) = finish(p, before, after, now);
            if end > due {
                if count == 0 {
                    return None;
                }
                after[1 - reverse] -= 1;
                stop = true;
                break;
            }
            count += 1;
        }
        if count == 0 {
            now = events.last()?.0;
            continue;
        }
        let (end, due) = finish(p, before, after, now);
        let latest = now + (due - end);
        let launch = latest.min(*expiry.get_or_insert(now + timer));
        if count < 8 && !stop && now < launch {
            now = events.last().map_or(launch, |x| x.0.min(launch));
            continue;
        }
        while demand.last().is_some_and(|x| x.0 < end) {
            arrived += demand.pop().unwrap().1;
        }
        if arrived - freed > p.hold_bytes {
            return None;
        }
        log.peak_bytes = log.peak_bytes.max(arrived - freed);
        freed += jobs(p, before, after).map(|j| j.held_bytes).sum::<u64>();
        log.waves.push(Wave {
            take: std::array::from_fn(|i| (after[i] - before[i]) as u32),
            start_ns: now,
            end_ns: end,
        });
        now = end;
        before = after;
        expiry = None;
    }
    log.end_ns = now;
    Some(log)
}
