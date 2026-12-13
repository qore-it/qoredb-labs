//! Latest starts for suffixes, plus forward replay of the supplied paths.
use qoredb_goals::envelope::{Plan, Report, Schedule};

struct Space<'a> {
    plan: &'a Plan,
    arrivals: Vec<(u64, u64)>,
    prefixes: [Vec<u64>; 2],
    tickets: Vec<[usize; 2]>,
}

impl<'a> Space<'a> {
    fn new(plan: &'a Plan) -> Self {
        let prefixes = plan.lanes.each_ref().map(|lane| {
            let mut v = vec![0];
            for j in lane {
                v.push(v.last().unwrap() + j.held_bytes);
            }
            v
        });
        let mut order: Vec<_> = plan
            .lanes
            .iter()
            .enumerate()
            .flat_map(|(lane, row)| row.iter().map(move |j| (j.at_ns, 1 - lane, j.held_bytes)))
            .collect();
        order.sort_by_key(|&(time, tie, _)| (time, tie));
        let mut cut = [0, 0];
        let mut tickets = vec![cut];
        let mut arrivals = Vec::new();
        let mut total = 0;
        for (at, tie, size) in order {
            cut[1 - tie] += 1;
            total += size;
            arrivals.push((at, total));
            tickets.push(cut);
        }
        Self {
            plan,
            arrivals,
            prefixes,
            tickets,
        }
    }

    fn freed(&self, c: [usize; 2]) -> u64 {
        self.prefixes[0][c[0]] + self.prefixes[1][c[1]]
    }

    fn limit(&self, cut: [usize; 2], hold: u64) -> u64 {
        let maximum = hold.saturating_add(self.freed(cut));
        let i = self.arrivals.partition_point(|&(_, n)| n <= maximum);
        self.arrivals.get(i).map_or(self.plan.frame_ns, |e| e.0)
    }

    fn duration(&self, step: u64, serial: u64) -> Option<u64> {
        let budget = 100 - self.plan.reserve_percent;
        let work = (u128::from(step) + u128::from(serial)) * 100;
        u64::try_from(work.div_ceil(u128::from(budget))).ok()
    }

    fn feasible(&self, ticket: bool, step: u64, hold: u64) -> bool {
        let [a, b] = self.plan.lanes.each_ref().map(Vec::len);
        let stride = b + 1;
        let index = |i: usize, j: usize| if ticket { i + j } else { i * stride + j };
        let end = index(a, b);
        let mut latest = vec![None; end + 1];
        latest[end] = Some(self.plan.frame_ns);
        for state in (0..end).rev() {
            let before = if ticket {
                self.tickets[state]
            } else {
                [state / stride, state % stride]
            };
            let limit = self.limit(before, hold);
            let w = self.plan.width as usize;
            for count in 1..=w.min(a + b - before[0] - before[1]) {
                let (min, max) = if ticket {
                    let next = self.tickets[state + count][0] - before[0];
                    (next, next)
                } else {
                    (
                        count.saturating_sub(b - before[1]),
                        count.min(a - before[0]),
                    )
                };
                for x in min..=max {
                    let after = [before[0] + x, before[1] + count - x];
                    let Some(next) = latest[index(after[0], after[1])] else {
                        continue;
                    };
                    let mut chunk = Chunk::new(limit.min(next));
                    if !chunk.extend(self.plan, before, after) {
                        continue;
                    }
                    let Some(cost) = self.duration(step, chunk.serial) else {
                        continue;
                    };
                    let Some(start) = chunk.by.checked_sub(cost) else {
                        continue;
                    };
                    if chunk.ready <= start {
                        latest[state] = latest[state].max(Some(start));
                    }
                }
            }
        }
        latest[0].is_some()
    }

    fn replay(&self, ticket: bool, s: &Schedule) -> Result<(), String> {
        let mut cut = [0, 0];
        let mut end = 0;
        let mut peak = 0;
        for wave in &s.waves {
            let count = u64::from(wave.take[0]) + u64::from(wave.take[1]);
            if count == 0 || count > u64::from(self.plan.width) {
                return Err("bad width".into());
            }
            let after = [
                cut[0] + wave.take[0] as usize,
                cut[1] + wave.take[1] as usize,
            ];
            if (0..2).any(|i| after[i] > self.plan.lanes[i].len()) {
                return Err("past the end".into());
            }
            if ticket && self.tickets[after[0] + after[1]] != after {
                return Err("ticket order".into());
            }
            let mut group = Chunk::new(self.plan.frame_ns);
            if !group.extend(self.plan, cut, after) {
                return Err("crossed a barrier".into());
            }
            let start = end.max(group.ready);
            let cost = self
                .duration(s.step_ns, group.serial)
                .ok_or("cost overflow")?;
            end = start.checked_add(cost).ok_or("clock overflow")?;
            if start != wave.start_ns || end != wave.end_ns || end > group.by {
                return Err("incorrect completion".into());
            }
            let n = self.arrivals.partition_point(|&(time, _)| time < end);
            peak = peak.max(self.arrivals[n - 1].1 - self.freed(cut));
            cut = after;
        }
        if cut != self.plan.lanes.each_ref().map(Vec::len)
            || peak > self.plan.hold_bytes
            || peak != s.peak_bytes
            || end != s.end_ns
        {
            return Err("incomplete trace, peak or finish".into());
        }
        Ok(())
    }
}

struct Chunk {
    serial: u64,
    ready: u64,
    by: u64,
}

impl Chunk {
    fn new(by: u64) -> Self {
        Self {
            serial: 0,
            ready: 0,
            by,
        }
    }
    fn extend(&mut self, p: &Plan, cut: [usize; 2], after: [usize; 2]) -> bool {
        let mut hot = false;
        for side in 0..2 {
            for job in &p.lanes[side][cut[side]..after[side]] {
                if (job.hot && hot) || job.after_other as usize > cut[1 - side] {
                    return false;
                }
                hot |= job.hot;
                self.ready = self.ready.max(job.ready_ns);
                self.serial += job.serial_ns;
                self.by = self.by.min(job.by_ns);
            }
        }
        true
    }
}

pub(super) fn check(p: &Plan, r: &Report) -> Result<u64, String> {
    let space = Space::new(p);
    let mut proofs = 0;
    for (ticket, result) in [(false, &r.merge), (true, &r.ticket)] {
        let fits = |step| space.feasible(ticket, step, p.hold_bytes);
        if let Some(s) = result {
            let next = s.step_ns.checked_add(1).ok_or("invalid step")?;
            if !fits(s.step_ns) || fits(next) {
                return Err("wrong step boundary".into());
            }
            space.replay(ticket, s)?;
            proofs += 3;
        } else {
            if fits(0) {
                return Err("false impossibility".into());
            }
            proofs += 1;
        }
    }
    let accepts = |cap| space.feasible(false, p.probe_ns, cap);
    if let Some(n) = r.min_hold_bytes {
        if n == 0 || !accepts(n) || accepts(n - 1) {
            return Err("not minimal hold".into());
        }
        proofs += 2;
    } else {
        if accepts(u64::MAX) {
            return Err("false buffer impossibility".into());
        }
        proofs += 1;
    }
    Ok(proofs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb_goals::TaskKey;
    use qoredb_goals::envelope::{Job, Wave};

    fn example() -> (Plan, Report) {
        let first = Job {
            at_ns: 0,
            ready_ns: 0,
            by_ns: 1000,
            serial_ns: 10,
            held_bytes: 100,
            hot: false,
            after_other: 0,
        };
        let mut next = first;
        next.after_other = 1;
        let p = Plan {
            schema: "qoredb-goals/envelope/v1".into(),
            task: TaskKey::new("toy", "mix"),
            width: 2,
            reserve_percent: 20,
            frame_ns: 1000,
            probe_ns: 32,
            hold_bytes: 200,
            lanes: [vec![next], vec![first]],
        };
        let s = Schedule {
            step_ns: 390,
            peak_bytes: 200,
            end_ns: 1000,
            waves: vec![
                Wave {
                    take: [0, 1],
                    start_ns: 0,
                    end_ns: 500,
                },
                Wave {
                    take: [1, 0],
                    start_ns: 500,
                    end_ns: 1000,
                },
            ],
        };
        let r = Report {
            schema: "qoredb-goals/envelope-report/v1".into(),
            task: p.task.clone(),
            plan_sha256: String::new(),
            qualification_evidence: false,
            probe_ns: p.probe_ns,
            merge: Some(s.clone()),
            ticket: Some(s),
            min_hold_bytes: Some(200),
        };
        (p, r)
    }

    #[test]
    fn barrier_round_trip() {
        let (p, r) = example();
        assert_eq!(check(&p, &r), Ok(8));
    }

    #[test]
    fn rejects_suboptimal_step_and_false_impossibility() {
        let (p, mut r) = example();
        r.merge.as_mut().unwrap().step_ns -= 1;
        assert!(check(&p, &r).is_err());
        r.merge = None;
        assert!(check(&p, &r).is_err());
    }

    #[test]
    fn rejects_wrong_peak_minimum_and_end() {
        let (p, mut r) = example();
        r.min_hold_bytes = Some(201);
        assert!(check(&p, &r).is_err());
        r.min_hold_bytes = None;
        assert!(check(&p, &r).is_err());
        r.min_hold_bytes = Some(200);
        r.merge.as_mut().unwrap().peak_bytes = 199;
        assert!(check(&p, &r).is_err());
        r.merge.as_mut().unwrap().peak_bytes = 200;
        r.ticket.as_mut().unwrap().waves[0].end_ns += 1;
        assert!(check(&p, &r).is_err());
    }

    #[test]
    fn barrier_and_ticket_order_precede_the_batch() {
        let (p, mut r) = example();
        let s = r.ticket.as_mut().unwrap();
        s.waves.swap(0, 1);
        let space = Space::new(&p);
        assert_eq!(space.replay(true, s).unwrap_err(), "ticket order");
        assert_eq!(space.replay(false, s).unwrap_err(), "crossed a barrier");
    }

    #[test]
    fn infeasible_even_with_unlimited_hold() {
        let (mut p, mut r) = example();
        p.lanes[1][0].by_ns = 1;
        r.ticket = None;
        r.merge = None;
        r.min_hold_bytes = None;
        assert_eq!(check(&p, &r), Ok(3));
    }
}
