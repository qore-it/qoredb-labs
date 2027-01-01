//! Aggregate host telemetry for paired backup trials.
//!
//! `Recorder::start` resolves the calling writer thread's schedstat path and
//! the scratch filesystem's block device before sampling, then records
//! approximately 50 ms samples on a background thread. It returns only after
//! the real sampled baseline spans at least 1.1 s. `finish` stops, joins,
//! appends a final sample and maps every sample to microseconds relative to
//! the supplied origin (values may be negative).
//!
//! `summarize` selects the last sample at or before `from` and the first at or
//! after `to`, then accounts over that bracketing slice. Valid output carries
//! integer totals, average outstanding I/O and `write_response_us` when
//! derivable; invalid coverage, resets, non-increasing times or gaps above
//! 250 ms return `valid: false`, `low: false` and a diagnostic `reason` with
//! no fabricated counters. `low` applies the frozen crosswind thresholds by
//! exact integer comparison: CPU busy <=20%, CPU some <=10%, memory some and
//! I/O full <=1%, device busy <=20%.

#[path = "host/parse.rs"]
mod parse;
#[cfg(test)]
#[path = "host/tests.rs"]
mod tests;

use serde_json::{Value, json};
use std::io;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use parse::Sample;

const PERIOD: Duration = Duration::from_millis(50);
const BASELINE: Duration = Duration::from_millis(1100);
const MAX_SAMPLES: usize = 12_000;
const MAX_GAP_US: i64 = 250_000;

struct Observation {
    at: Instant,
    sample: Sample,
}

pub struct Recorder {
    stop: Option<SyncSender<()>>,
    worker: Option<JoinHandle<io::Result<Vec<Observation>>>>,
}

impl Recorder {
    pub fn start(dir: &Path) -> io::Result<Self> {
        Self::prepare(dir, false)
    }

    pub fn seek_low_entry(dir: &Path) -> io::Result<Self> {
        Self::prepare(dir, true)
    }

    fn prepare(dir: &Path, seek_low: bool) -> io::Result<Self> {
        let paths = parse::paths(dir)?;
        let (stop_tx, stop_rx) = mpsc::sync_channel::<()>(1);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("host-sampler".into())
            .spawn(move || run(paths, stop_rx, ready_tx, seek_low))?;
        let mut recorder = Self {
            stop: Some(stop_tx),
            worker: Some(worker),
        };
        let limit = if seek_low { 40 } else { 10 };
        if ready_rx.recv_timeout(Duration::from_secs(limit)).is_err() {
            recorder.stop()?;
            return Err(io::Error::other(
                "host baseline unavailable within deadline",
            ));
        }
        Ok(recorder)
    }

    fn stop(&mut self) -> io::Result<Vec<Observation>> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        self.worker
            .take()
            .ok_or_else(|| io::Error::other("sampler already stopped"))?
            .join()
            .map_err(|_| io::Error::other("host sampler panicked"))?
    }

    pub fn finish(mut self, origin: Instant) -> io::Result<Vec<Sample>> {
        Ok(self
            .stop()?
            .into_iter()
            .map(|mut obs| {
                obs.sample.at_us = relative_us(obs.at, origin);
                obs.sample
            })
            .collect())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.stop();
        }
    }
}

fn run(
    paths: parse::Paths,
    stop: Receiver<()>,
    ready: SyncSender<()>,
    seek_low: bool,
) -> io::Result<Vec<Observation>> {
    let first = parse::read(&paths)?;
    let first_at = Instant::now();
    let mut samples = vec![Observation {
        at: first_at,
        sample: first,
    }];
    let mut acknowledged = false;
    while samples.len() < MAX_SAMPLES {
        let finished = stop.recv_timeout(PERIOD) != Err(RecvTimeoutError::Timeout);
        let mut sample = parse::read(&paths)?;
        let at = Instant::now();
        sample.at_us = relative_us(at, first_at);
        samples.push(Observation { at, sample });
        if finished {
            return Ok(samples);
        }
        if !acknowledged && at - first_at >= BASELINE {
            if seek_low && at - first_at < Duration::from_secs(30) {
                let slice = &samples[samples.len().saturating_sub(24)..];
                let window: Vec<_> = slice.iter().map(|s| s.sample.clone()).collect();
                let end = window.last().unwrap().at_us;
                if summarize(&window, end - 1_000_000, end)?["low"] != true {
                    continue;
                }
            }
            acknowledged = true;
            ready
                .send(())
                .map_err(|_| io::Error::other("host observer closed"))?;
        }
    }
    Err(io::Error::other("host sample cap reached"))
}

fn relative_us(at: Instant, origin: Instant) -> i64 {
    match at.checked_duration_since(origin) {
        Some(duration) => i64::try_from(duration.as_micros()).unwrap_or(i64::MAX),
        None => match i64::try_from(origin.duration_since(at).as_micros()) {
            Ok(us) => -us,
            Err(_) => i64::MIN,
        },
    }
}

fn invalid(reason: impl Into<String>) -> Value {
    json!({"valid": false, "low": false, "reason": reason.into()})
}

fn ratio(value: u64, scale: u64, divisor: u64) -> u64 {
    let result = u128::from(value) * u128::from(scale) / u128::from(divisor);
    u64::try_from(result).unwrap_or(u64::MAX)
}

pub fn summarize(samples: &[Sample], from: i64, to: i64) -> io::Result<Value> {
    if samples.len() < 2 {
        return Ok(invalid("fewer than two samples"));
    }
    if to <= from {
        return Ok(invalid("invalid observation interval"));
    }
    for pair in samples.windows(2) {
        if pair[1].at_us <= pair[0].at_us {
            return Ok(invalid("sample times not strictly increasing"));
        }
    }
    let Some(left) = samples.iter().rposition(|sample| sample.at_us <= from) else {
        return Ok(invalid("missing sample at or before from"));
    };
    let Some(right) = samples.iter().position(|sample| sample.at_us >= to) else {
        return Ok(invalid("missing sample at or after to"));
    };
    if left >= right {
        return Ok(invalid("missing bracketing coverage"));
    }
    let span = &samples[left..=right];
    let elapsed = span[span.len() - 1].at_us.checked_sub(span[0].at_us);
    let Some(elapsed) = elapsed.filter(|elapsed| *elapsed > 0) else {
        return Ok(invalid("zero elapsed observation time"));
    };
    let mut max_gap = 0i64;
    for pair in span.windows(2) {
        let Some(gap) = pair[1]
            .at_us
            .checked_sub(pair[0].at_us)
            .filter(|gap| *gap > 0)
        else {
            return Ok(invalid("zero sample gap"));
        };
        if gap > MAX_GAP_US {
            return Ok(invalid("sample gap exceeds 250 ms"));
        }
        max_gap = max_gap.max(gap);
    }
    type Counter = (&'static str, fn(&Sample) -> u64);
    let counters: [Counter; 12] = [
        ("cpu_total", |s| s.cpu_total),
        ("cpu_busy", |s| s.cpu_busy),
        ("cpu_some_us", |s| s.cpu_some_us),
        ("io_some_us", |s| s.io_some_us),
        ("io_full_us", |s| s.io_full_us),
        ("memory_some_us", |s| s.memory_some_us),
        ("dev_writes", |s| s.dev_writes),
        ("dev_write_ms", |s| s.dev_write_ms),
        ("dev_busy_ms", |s| s.dev_busy_ms),
        ("dev_weighted_ms", |s| s.dev_weighted_ms),
        ("run_ns", |s| s.run_ns),
        ("wait_ns", |s| s.wait_ns),
    ];
    for (name, get) in counters {
        if span.windows(2).any(|pair| get(&pair[1]) < get(&pair[0])) {
            return Ok(invalid(format!("required counter reset: {name}")));
        }
    }
    let first = &span[0];
    let last = &span[span.len() - 1];
    let cpu_total = last.cpu_total - first.cpu_total;
    if cpu_total == 0 {
        return Ok(invalid("zero CPU time delta"));
    }
    let cpu_busy = last.cpu_busy - first.cpu_busy;
    let cpu_some = last.cpu_some_us - first.cpu_some_us;
    let io_some = last.io_some_us - first.io_some_us;
    let io_full = last.io_full_us - first.io_full_us;
    let memory_some = last.memory_some_us - first.memory_some_us;
    let disk_writes = last.dev_writes - first.dev_writes;
    let write_ms = last.dev_write_ms - first.dev_write_ms;
    let busy_ms = last.dev_busy_ms - first.dev_busy_ms;
    let weighted_ms = last.dev_weighted_ms - first.dev_weighted_ms;
    let elapsed_us = u64::try_from(elapsed).unwrap_or(u64::MAX);
    let cpu_busy_permille = ratio(cpu_busy, 1000, cpu_total);
    let disk_busy_permille = ratio(busy_ms, 1_000_000, elapsed_us);
    let min_available_kib = span.iter().map(|s| s.avail_kib).min().unwrap_or(0);
    let max_dirty_kib = span.iter().map(|s| s.dirty_kib).max().unwrap_or(0);
    let max_writeback_kib = span.iter().map(|s| s.writeback_kib).max().unwrap_or(0);
    let max_inflight = span.iter().map(|s| s.dev_inflight).max().unwrap_or(0);
    let writer_run_us = ratio(last.run_ns - first.run_ns, 1, 1000);
    let sched_wait_us = ratio(last.wait_ns - first.wait_ns, 1, 1000);
    let write_response_us = (disk_writes > 0).then(|| ratio(write_ms, 1000, disk_writes));
    let low = u128::from(cpu_busy) * 1000 <= 200 * u128::from(cpu_total)
        && u128::from(cpu_some) * 1000 <= 100 * u128::from(elapsed_us)
        && u128::from(memory_some) * 1000 <= 10 * u128::from(elapsed_us)
        && u128::from(io_full) * 1000 <= 10 * u128::from(elapsed_us)
        && u128::from(busy_ms) * 1_000_000 <= 200 * u128::from(elapsed_us);
    Ok(json!({
        "valid": true,
        "low": low,
        "elapsed_us": elapsed_us,
        "max_gap_us": max_gap,
        "cpu_busy_permille": cpu_busy_permille,
        "cpu_some_us": cpu_some,
        "io_some_us": io_some,
        "io_full_us": io_full,
        "memory_some_us": memory_some,
        "min_available_kib": min_available_kib,
        "max_dirty_kib": max_dirty_kib,
        "max_writeback_kib": max_writeback_kib,
        "disk_busy_permille": disk_busy_permille,
        "disk_writes": disk_writes,
        "write_ms": write_ms,
        "max_inflight": max_inflight,
        "disk_weighted_ms": weighted_ms,
        "writer_run_us": writer_run_us,
        "sched_wait_us": sched_wait_us,
        "write_response_us": write_response_us,
        "avg_inflight_milli":ratio(weighted_ms,1_000_000,elapsed_us),
    }))
}
