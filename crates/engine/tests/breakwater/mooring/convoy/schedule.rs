//! Pure resolver statistics and work-conserving schedule replay.
use super::model;

pub(super) struct Schedule {
    pub peak_callers: u64,
    pub busy_excess_ns: u64,
}

pub(super) fn strict_overlap(a: [u64; 2], b: [u64; 2]) -> bool {
    a[0].max(b[0]) < a[1].min(b[1])
}

pub(super) fn median(values: &mut [u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        let a = values[n / 2 - 1];
        let b = values[n / 2];
        a + (b - a) / 2
    }
}

pub(super) fn p99(values: &mut [u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    values[(values.len() * 99).div_ceil(100) - 1]
}

pub(super) fn replay(groups: &[[u64; 3]], resolve_ns: &[u64], free_resolve: bool) -> Schedule {
    assert!(!groups.is_empty() && groups.len().is_multiple_of(4));
    let blocks = groups.len() / 4;
    let offers = (blocks * 8) as u64;
    assert_eq!(resolve_ns.len(), blocks);
    let mut ends = Vec::with_capacity(groups.len());
    let mut cursor = 0u64;
    for (index, &[first, start, end]) in groups.iter().enumerate() {
        assert!(end >= start);
        let slot = index % 4;
        let width = model::WIDTHS[slot];
        let mut service = end - start;
        if free_resolve && slot == 0 {
            service = service.checked_sub(resolve_ns[index / 4]).unwrap();
        }
        let due = (first + width - 2) * model::PERIOD_NS;
        let begin = cursor.max(due);
        let finish = begin + service;
        ends.push(finish);
        cursor = finish;
    }
    let mut completion = Vec::with_capacity(offers as usize);
    for (index, &end) in ends.iter().enumerate() {
        for _ in 0..model::WIDTHS[index % 4] {
            completion.push(end);
        }
    }
    assert_eq!(completion.len() as u64, offers);
    let mut peak = 0u64;
    for k in 0..completion.len() {
        let due = k as u64 * model::PERIOD_NS;
        let done = completion[..k].partition_point(|&value| value <= due);
        let active = 1 + (k - done) as u64;
        peak = peak.max(active);
    }
    let mut busy_excess = 0u64;
    for (index, group) in groups.iter().enumerate() {
        let first = group[0];
        if first + 8 <= offers {
            let deadline = (first + 7) * model::PERIOD_NS;
            busy_excess = busy_excess.max(ends[index].saturating_sub(deadline));
        }
    }
    Schedule {
        peak_callers: peak,
        busy_excess_ns: busy_excess,
    }
}
