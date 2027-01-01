//! Matched host evidence. Work completed after the common horizon earns no credit.
use super::host::{self, Sample};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;

#[path = "contention/convoy.rs"]
mod convoy;

const PERIOD_NS: u64 = 16_000_000;
const SIDE_US: u64 = 8_000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    pub protocol: String,
    pub index: usize,
    pub busy: bool,
    pub mode: String,
    pub samples: Vec<Sample>,
    pub receipts: Vec<(u64, u64)>,
    pub sources: Vec<[u64; 2]>,
    pub groups: Vec<[u64; 3]>,
    pub receiver: [u64; 4],
}

fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("inconsistent contention evidence"))
    }
}

fn load(busy: bool, slots: u64, receipts: &[(u64, u64)]) -> io::Result<([u64; 8], bool)> {
    check(slots.is_multiple_of(8) && (32..=8192).contains(&slots))?;
    check(busy || receipts.is_empty())?;
    let mut bins = [0; 8];
    let mut previous = None;
    for &(slot, at) in receipts {
        check(slot < slots && at >= slot * SIDE_US)?;
        if let Some((last, seen)) = previous {
            check(slot > last && at >= seen)?;
        }
        previous = Some((slot, at));
        if at < slots * SIDE_US {
            bins[(at / (slots * SIDE_US / 8)) as usize] += 1;
        }
    }
    let delivered = bins.iter().sum::<u64>() >= slots / 2 && bins.iter().all(|&n| n >= slots / 32);
    Ok((bins, !busy || delivered))
}

fn overlaps(a: [u64; 2], b: [u64; 2]) -> u64 {
    a[1].min(b[1]).saturating_sub(a[0].max(b[0]))
}

impl Timeline {
    fn check_calls(&self, row: &Value) -> io::Result<u64> {
        let n = self.sources.len();
        check((16..=4096).contains(&n) && n.is_multiple_of(16))?;
        check(self.groups.len() == n / 8 * 5 && self.samples.len() <= 12000)?;
        let mut issued = 0;
        let mut service = 0;
        let mut ordinary = 0;
        let mut wait = vec![];
        let mut replies = vec![];
        let mut last = 0;
        let mut peak = 0;
        for (k, &[first, start, end]) in self.groups.iter().enumerate() {
            let width = [2, 2, 1, 2, 1][k % 5];
            check(first == issued + 1 && start >= last && end >= start)?;
            service += end - start;
            let mut before = start;
            for _ in 0..width {
                let due = issued * PERIOD_NS;
                let [a, b] = self.sources[issued as usize];
                check(start >= due && a >= before && b >= a && b <= end)?;
                before = b;
                ordinary += b - a;
                peak = peak.max(replies.len() + 1 - replies.partition_point(|&at| at <= due));
                replies.push(end);
                wait.push(end - due);
                issued += 1;
            }
            last = end;
        }
        wait.sort_unstable();
        let clock = &row["clock"];
        check(issued == n as u64 && clock["offers"] == n && row["service_ns"] == service)?;
        check(clock["ordinary_us"] == ordinary / 1000 && clock["span_us"] == last / 1000)?;
        check(
            row["max_callers"] == peak
                && clock["scheduled_p99_us"] == wait[(n * 99).div_ceil(100) - 1] / 1000,
        )?;
        check(clock["replies"] == replies.partition_point(|&at| at <= issued * PERIOD_NS))?;
        Ok(last)
    }

    pub fn analyze(&self, row: &Value) -> io::Result<Value> {
        let last = self.check_calls(row)?;
        self.finish(row, self.sources.len() as u64, last)
    }

    fn finish(&self, row: &Value, count: u64, last: u64) -> io::Result<Value> {
        let (bins, delivered) = load(self.busy, count * 2, &self.receipts)?;
        let credited = bins.iter().sum::<u64>();
        let [a, b, c, d] = self.receiver;
        let completion = row["completion_ns"]
            .as_u64()
            .ok_or_else(|| io::Error::other("copy end"))?;
        check(
            row["copy_start_ns"]
                .as_u64()
                .is_some_and(|start| start <= a)
                && a <= b
                && b <= c
                && c <= d
                && d <= completion,
        )?;
        check(self.mode == row["mode"] && matches!(self.mode.as_str(), "Alone" | "Paced"))?;
        let end = count * PERIOD_NS;
        if self.mode == "Alone" {
            check(a >= end.max(last))?;
        }
        let observe = |from: i64, to: i64| host::summarize(&self.samples, from, to);
        // Never let the first foreground or injected write classify the baseline.
        let pre_end = self
            .samples
            .iter()
            .rev()
            .find(|s| s.at_us < 0)
            .map_or(0, |s| s.at_us);
        let pre = observe(pre_end - 1_000_000, pre_end)?;
        let window = observe(0, (end / 1000) as i64)?;
        let all = observe(
            pre_end - 1_000_000,
            completion.max(last).max(end).div_ceil(1000) as i64,
        )?;
        let (i, &peak) = self
            .sources
            .iter()
            .enumerate()
            .max_by_key(|(_, s)| s[1] - s[0])
            .unwrap();
        let peak_host = observe(
            (peak[0] / 1000) as i64,
            (peak[1].div_ceil(1000).max(peak[0] / 1000 + 1)) as i64,
        )?;
        let stalls = |limit| self.sources.iter().filter(move |s| s[1] - s[0] >= limit);
        let stalls100 = stalls(100_000_000).count();
        let stalls128 = stalls(128_000_000).count();
        let sync_stalls = stalls(100_000_000)
            .filter(|&&s| overlaps(s, [a, b]) > 0)
            .count();
        let sync_wait: u64 = self.sources.iter().map(|&s| overlaps(s, [a, b])).sum();
        let valid = pre["valid"] == true && window["valid"] == true && all["valid"] == true;
        let outcome = json!({
            "index":self.index,"mode":self.mode,"busy":self.busy,"delivered":delivered,
            "slots":count*2,"credited":credited,"late":self.receipts.len() as u64-credited,
            "bins":bins,"valid":valid,"admissible":valid && delivered,
            "low_entry":valid && pre["low"]==true,"entry":pre,"window":window,
            "full_interval":all,"peak_host":peak_host,
            "stalls100":stalls100,"stalls128":stalls128,"sync_stalls":sync_stalls,
            "source_in_sync_ns":sync_wait,"peak_slot":i+1,"peak_ns":peak,
            "peak_in_sync_ns":overlaps(peak,[a,b]),"receiver_ns":self.receiver,
            "sync_ns":b-a,"publication_ns":d-c,"manifest_tail_ns":completion-d,
        });
        Ok(outcome)
    }
}

#[test]
fn credit_needs_real_overlap_and_consistent_slot_order() {
    let all: Vec<_> = (0..32).map(|n| (n, n * SIDE_US + 10)).collect();
    assert!(load(true, 32, &all).unwrap().1);
    assert!(!load(true, 32, &all[..28]).unwrap().1);
    assert!(
        !load(
            true,
            32,
            &all.iter().step_by(3).copied().collect::<Vec<_>>()
        )
        .unwrap()
        .1
    );
    let mut late = all.clone();
    late[31].1 = 32 * SIDE_US;
    assert_eq!(load(true, 32, &late).unwrap().0[7], 3);
    assert!(load(false, 32, &all).is_err());
    assert!(load(true, 32, &[(0, 12), (0, 13)]).is_err());
    assert!(load(true, 32, &[(1, 7999)]).is_err());
    assert_eq!(overlaps([1, 10], [10, 20]), 0);
    assert_eq!(overlaps([1, 11], [10, 20]), 1);
    assert_eq!(overlaps([1, 30], [10, 20]), 10);
}
