//! Independent D065 dispatch history, live-round and replay-probe audit.
use super::*;

mod live;
#[cfg(test)]
mod tests;

const LIMIT: u64 = 120_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub(in crate::order_check) struct Phases {
    pub inspect_ns: u64,
    pub offer_ns: u64,
    pub publish_ns: u64,
    pub apply_ns: u64,
    pub longest_ledger_ns: u64,
    pub replay_entry_ns: u64,
    pub replay_exit_ns: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::order_check) struct Window {
    pub phases: Phases,
    pub useful: u64,
    pub rounds: u64,
    pub live_ns: u64,
    pub outside_ns: u64,
    pub replay_ns: u64,
    pub replay_cpu_ns: u64,
    pub bytes: u64,
    pub peak_frame: u64,
}

pub(super) fn check(
    root: &Path,
    index: usize,
    s: &order::dispatch::Sample,
    domain: [u8; 16],
    volumes: &mut [Option<Value>; 2],
) -> Result<Vec<Window>> {
    Ok(checked_trace(root, index, s, domain, volumes)?.0)
}

pub(in crate::order_check) fn checked_trace(
    root: &Path,
    index: usize,
    s: &order::dispatch::Sample,
    domain: [u8; 16],
    volumes: &mut [Option<Value>; 2],
) -> Result<(Vec<Window>, Vec<Exchange>)> {
    require(
        s.history.case == s.case.wave(),
        "dispatch history case changed",
    )?;
    require(
        s.launch_ns <= s.ready_ns
            && s.ready_ns <= s.elected_ns
            && s.elected_ns <= s.history.start_ns
            && s.history.drained_ns <= s.stopped_ns
            && s.stopped_ns <= s.replay_begin_ns
            && s.replay_begin_ns <= s.replay_ready_ns
            && s.replay_ready_ns <= s.replay_end_ns
            && s.replay_end_ns <= LIMIT,
        "dispatch phases out of order or beyond limit",
    )?;
    require((1..=128 * LIMIT).contains(&s.cpu_ns), "invalid process cpu")?;
    let shape = s.case.shape;
    let h = history::waves::expected(domain, shape)?;
    require(
        h.runs.len() == 3 && h.cuts.len() == 25,
        "unexpected dispatch history shape",
    )?;
    waves::checked(&s.history, &h)?;
    require(
        s.history.abandoned_ns == s.history.drained_ns
            && s.stopped_ns
                .checked_add(s.history.reopen_ns)
                .is_some_and(|end| end <= s.replay_begin_ns),
        "drain and recovery timings disagree",
    )?;
    require(
        s.history.recovered.len() == 25 && s.history.recovered == h.cuts,
        "restored cut count changed",
    )?;
    let image = file::oracle::image(domain, shape)?;
    require(
        image.records.len() == 3
            && s.records.iter().enumerate().all(|(i, digest)| {
                image
                    .records
                    .get(i)
                    .is_some_and(|record| *digest == sha256_hex(record))
            }),
        "changed indexed record digest",
    )?;
    waves::storage_check(&s.history, &h)?;
    let cfg = json!({
        "domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]
    });
    let packet = root.join(format!("wave-{index:03}.json"));
    let raw = pinned(&packet, &s.history.wire_sha256, 2 * 1024 * 1024)?;
    let trace: Vec<Exchange> = serde_json::from_slice(&raw)?;
    let charges =
        wire::waves::audit_pending(&trace, &s.history, &h, &cfg, volumes, s.case.pending)?;
    waves::storage_ledger(&s.history, &h, &cfg, &*volumes)?;
    let windows = live::check(&trace, s, &h, charges.bytes)?;
    let mut useful = 0u64;
    for window in &windows {
        useful = useful
            .checked_add(window.useful)
            .ok_or_else(|| bad("useful byte overflow"))?;
    }
    require(useful == image.useful, "dispatch useful bytes changed")?;
    Ok((windows, trace))
}
