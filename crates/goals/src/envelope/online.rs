use super::{Plan, Pressure, Schedule, Wave};

struct Pending {
    take: [u32; 2],
    serial: u64,
    deadline: u64,
    next: u64,
    launch: bool,
}

fn pack(plan: &Plan, cut: [usize; 2], now: u64, limited: bool) -> Pending {
    let mut group = Pending {
        take: [0, 0],
        serial: 0,
        deadline: plan.frame_ns,
        next: u64::MAX,
        launch: false,
    };
    let mut hot = false;
    let mut expensive = false;
    for _ in 0..plan.width {
        let mut next = u64::MAX;
        let mut barrier = false;
        let candidate = [1, 0]
            .into_iter()
            .filter_map(|i| {
                let job = plan.lanes[i].get(cut[i] + group.take[i] as usize)?;
                if job.ready_ns > now {
                    next = next.min(job.ready_ns);
                    return None;
                }
                if (job.hot && hot)
                    || job.after_other as usize > cut[1 - i]
                    || (limited && expensive && job.serial_ns > plan.probe_ns)
                {
                    barrier = true;
                    return None;
                }
                Some((i, job))
            })
            .min_by_key(|(_, j)| j.by_ns);
        let Some((side, j)) = candidate else {
            group.next = next;
            group.launch = barrier;
            return group;
        };
        let cost = plan.duration(plan.probe_ns, group.serial + j.serial_ns);
        let due = group.deadline.min(j.by_ns);
        if group.serial > 0 && now + cost > due {
            group.launch = true;
            return group;
        }
        group.deadline = due;
        group.take[side] += 1;
        group.serial += j.serial_ns;
        hot |= j.hot;
        expensive |= j.serial_ns > plan.probe_ns;
    }
    group.launch = true;
    group
}

pub(super) fn dispatch(plan: &Plan, timer: u64, limited: bool) -> Option<Schedule> {
    let pressure = Pressure::new(plan);
    let done = plan.lanes.each_ref().map(Vec::len);
    let mut cut = [0, 0];
    let mut now = 0;
    let mut expires = None;
    let mut schedule = Schedule {
        step_ns: plan.probe_ns,
        peak_bytes: 0,
        end_ns: 0,
        waves: vec![],
    };
    while cut != done {
        let g = pack(plan, cut, now, limited);
        if g.serial == 0 {
            if g.next > plan.frame_ns {
                return None;
            }
            now = g.next;
            continue;
        }
        let work = plan.duration(plan.probe_ns, g.serial);
        let latest = g.deadline.checked_sub(work)?;
        if latest < now {
            return None;
        }
        let wake = (*expires.get_or_insert_with(|| now.saturating_add(timer))).min(latest);
        if !g.launch && wake > now {
            now = g.next.min(wake);
            continue;
        }
        let end = now + work;
        schedule.peak_bytes = schedule.peak_bytes.max(pressure.held(cut, end));
        if schedule.peak_bytes > plan.hold_bytes {
            return None;
        }
        schedule.waves.push(Wave {
            take: g.take,
            start_ns: now,
            end_ns: end,
        });
        for (n, take) in cut.iter_mut().zip(g.take) {
            *n += take as usize;
        }
        now = end;
        expires = None;
    }
    schedule.end_ns = now;
    Some(schedule)
}
