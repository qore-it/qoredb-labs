//! Convoy timeline: five source intervals per block of eight offers.
use super::*;

impl Timeline {
    fn check_calls_convoy(&self, row: &Value) -> io::Result<(u64, u64)> {
        check(self.sources.len().is_multiple_of(5))?;
        let blocks = (self.sources.len() / 5) as u64;
        let offers = blocks * 8;
        check((16..=4096).contains(&offers) && offers.is_multiple_of(16))?;
        check(self.groups.len() as u64 == blocks * 4 && self.samples.len() <= 12000)?;
        let mut issued_offers = 0u64;
        let mut issued_sources = 0usize;
        let mut service = 0u64;
        let mut ordinary = 0u64;
        let mut wait = vec![];
        let mut replies = vec![];
        let mut last = 0u64;
        let mut peak = 0u64;
        for (k, &[first, start, end]) in self.groups.iter().enumerate() {
            let slot = k % 4;
            let width = [4u64, 1, 2, 1][slot];
            let sources = [1usize, 1, 2, 1][slot];
            check(first == issued_offers + 1 && start >= last && end >= start)?;
            service += end - start;
            let due = (issued_offers + width - 1) * PERIOD_NS;
            check(start >= due)?;
            let mut before = start;
            for _ in 0..sources {
                let [a, b] = self.sources[issued_sources];
                check(a >= before && b >= a && b <= end)?;
                before = b;
                ordinary += b - a;
                issued_sources += 1;
            }
            for _ in 0..width {
                let due = issued_offers * PERIOD_NS;
                check(start >= due)?;
                let active = replies.len() + 1 - replies.partition_point(|&at| at <= due);
                peak = peak.max(active as u64);
                replies.push(end);
                wait.push(end - due);
                issued_offers += 1;
            }
            last = end;
        }
        check(issued_offers == offers && issued_sources == self.sources.len())?;
        wait.sort_unstable();
        let clock = &row["clock"];
        check(clock["offers"] == offers && row["service_ns"] == service)?;
        check(clock["ordinary_us"] == ordinary / 1000 && clock["span_us"] == last / 1000)?;
        check(
            row["max_callers"] == peak
                && clock["scheduled_p99_us"]
                    == wait[(offers as usize * 99).div_ceil(100) - 1] / 1000,
        )?;
        check(clock["replies"] == replies.partition_point(|&at| at <= offers * PERIOD_NS))?;
        Ok((last, offers))
    }

    pub fn analyze_convoy(&self, row: &Value) -> io::Result<Value> {
        let (last, offers) = self.check_calls_convoy(row)?;
        self.finish(row, offers, last)
    }
}

#[cfg(test)]
#[path = "convoy_tests.rs"]
mod tests;
