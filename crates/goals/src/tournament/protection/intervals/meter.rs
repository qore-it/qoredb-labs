use super::{BUDGET, Result, SECOND, Window, ensure};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Device {
    pub busy: Vec<(u64, u64)>,
    events: Vec<(u64, bool)>,
    starts: u64,
    bytes: u64,
}

impl Device {
    pub fn submit(&mut self, size: u64, issue: u64, begin: u64, end: u64) {
        self.starts += 1;
        self.bytes += size;
        self.busy.push((begin, end));
        self.events.extend([(issue, true), (end, false)]);
    }

    pub(super) fn finish(&mut self, depth: usize) -> Result<(u64, u64, usize)> {
        // End before start at equal timestamps: all intervals are half open.
        self.events.sort_unstable();
        let mut peak = 0;
        let mut live = 0usize;
        for &(_, open) in &self.events {
            if open {
                live += 1;
                peak = peak.max(live);
            } else {
                live -= 1;
            }
        }
        ensure(
            peak <= depth,
            "outstanding device commands exceed the pinned depth",
        )?;
        self.busy.sort_unstable();
        let (mut total, mut through) = (0, 0);
        for &(start, end) in &self.busy {
            total += end.saturating_sub(through.max(start));
            through = through.max(end);
        }
        Ok((total, through, peak))
    }
}

#[derive(Default)]
pub(super) struct Meter {
    pub devices: [Device; 3],
    pub status: [u64; 3],
    pub last_end: u64,
    pub cpu_ns: u64,
    pub latency: Vec<u64>,
    pub service_ns: u64,
    pub support_ns: u64,
}

impl Meter {
    pub fn finish(mut self, row: usize, w: &Window, depth: usize) -> Result<Value> {
        let [ack, refused, incomplete] = self.status;
        let complete = ack == w.count;
        ensure(
            ack + refused + incomplete == w.count && self.latency.len() == w.count as usize,
            "wrong window denominator",
        )?;
        let mut busy = [0; 3];
        let mut peak = [0; 3];
        for (i, d) in self.devices.iter_mut().enumerate() {
            let (active, end, count) = d.finish(depth)?;
            busy[i] = active;
            peak[i] = count;
            self.last_end = self.last_end.max(end);
        }
        let primary = &self.devices[0];
        if complete && w.occupancy() {
            ensure(
                primary.starts == 29_314 && primary.bytes == 754_718_720,
                "wrong protected occupancy load",
            )?;
        }
        let busiest = *busy.iter().max().unwrap();
        let measured = self.latency.iter().sum::<u64>();
        let worst = self
            .latency
            .iter()
            .enumerate()
            .max_by_key(|(_, v)| *v)
            .unwrap()
            .0;
        self.latency.sort_unstable();
        let max = self.latency[self.latency.len() - 1];
        let p99 = self.latency[(self.latency.len() * 99).div_ceil(100) - 1];
        let mut reasons = vec![];
        if refused > 0 {
            reasons.push("refused");
        }
        if incomplete > 0 {
            reasons.push("incomplete");
        }
        if w.count > 1 {
            if busiest > BUDGET {
                reasons.push("device_busy");
            }
            if self.last_end > SECOND {
                reasons.push("unfinished_at_boundary");
            }
        }
        let mut charge = Value::Null;
        if complete && !w.occupancy() {
            let prior = (w.count + w.count.div_ceil(3)) * 1_000;
            let elapsed = w.non_device_ns - prior + self.service_ns;
            let cpu = w.cpu_ns - 2 * prior + self.support_ns;
            if elapsed > w.budget_ns {
                reasons.push("coupled_elapsed");
            }
            if cpu > 4 * w.budget_ns {
                reasons.push("coupled_cpu");
            }
            if measured > w.budget_ns {
                reasons.push("observed_elapsed");
            }
            if self.cpu_ns > 4 * w.budget_ns {
                reasons.push("observed_cpu");
            }
            charge = json!({"budget_ns":w.budget_ns,"elapsed_ns":elapsed,"cpu_ns":cpu,
                "elapsed_margin_ns":w.budget_ns as i64-elapsed.max(measured) as i64,
                "cpu_margin_ns":(4*w.budget_ns) as i64-cpu.max(self.cpu_ns) as i64});
        }
        Ok(
            json!({"row":row,"label":w.label,"pending":w.pending,"late":w.late,"offered":w.count,
            "acknowledged":ack,"refused":refused,"incomplete":incomplete,"fits":reasons.is_empty(),
            "reasons":reasons,"primary_bytes":primary.bytes,"primary_starts":primary.starts,
            "device_busy_ns":busy,"busiest_ns":busiest,"peak_outstanding":peak,
            "last_end_ns":self.last_end,"observed_elapsed_ns":measured,"observed_cpu_ns":self.cpu_ns,
            "p99_ns":p99,"max_ns":max,"worst_seq":worst,"charge":charge}),
        )
    }
}
