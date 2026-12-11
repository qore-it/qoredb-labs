use serde::Serialize;

use super::Result;
use super::pressure::Sample;
use super::trace::SyncCall;

mod span;

pub const STALL_NS: u64 = 100_000_000;
const WINDOW_SLOP_NS: u64 = 2_000_000;
const TRACE_SLOP_NS: u64 = 50_000;

#[derive(Debug)]
pub struct WriteSpan {
    pub cycle: u64,
    pub sequence: u64,
    pub start_ns: u64,
    pub end_ns: u64,
    pub durable_ns: u64,
}

#[derive(Clone, Copy)]
pub struct Window {
    pub start_unix_ns: u64,
    pub end_unix_ns: u64,
    pub duration_ns: u64,
}

#[derive(Serialize)]
pub struct Joined {
    pub authority_syncs_in_window: usize,
    pub authority_syncs_outside_window: usize,
    pub epoch_low_ns: u64,
    pub epoch_high_ns: u64,
    pub max_sync_ns: u64,
    pub sync_total_ns: u64,
    pub window_pressure: PressureOverlap,
    pub stalls: Vec<Stall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub writes_with_extra_syncs: Option<Vec<ExtraSyncs>>,
}

#[derive(Serialize)]
pub struct ExtraSyncs {
    pub sequence: u64,
    pub calls: usize,
    pub write_service_ns: u64,
    pub durable_ns: u64,
    pub sync_wall_ns: u64,
}

#[derive(Serialize)]
pub struct Stall {
    pub cycle: u64,
    pub sequence: u64,
    pub durable_ns: u64,
    pub sync_wall_ns: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub durable_sync_wall_lower_ns: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub durable_sync_wall_upper_ns: Option<u64>,
    pub max_sync_ns: u64,
    pub first_sync_unix_ns: u64,
    pub last_sync_end_unix_ns: u64,
    pub pressure: PressureOverlap,
}

#[derive(Default, Serialize)]
pub struct PressureOverlap {
    pub covered_ns: u64,
    pub buckets: usize,
    pub max_gap_ns: Option<u64>,
    pub max_io_some_pct: Option<f64>,
    pub max_io_full_pct: Option<f64>,
    pub max_cpu_some_pct: Option<f64>,
    pub max_device_in_flight: Option<u64>,
    pub device_writes_in_overlapping_buckets: u64,
    pub device_write_ms_in_overlapping_buckets: u64,
    #[serde(skip_serializing_if = "super::pressure::is_zero")]
    pub device_write_ms_omitted_buckets: usize,
}

pub fn join(
    window: Window,
    writes: &[WriteSpan],
    calls: &[SyncCall],
    samples: &[Sample],
    by_span: bool,
) -> Result<Joined> {
    if window.end_unix_ns <= window.start_unix_ns || window.duration_ns == 0 {
        return Err("invalid wall/monotonic window".into());
    }
    let end_epoch = window
        .end_unix_ns
        .checked_sub(window.duration_ns)
        .ok_or_else(|| "window duration exceeds its wall end".to_owned())?;
    let mut low = window
        .start_unix_ns
        .max(end_epoch)
        .saturating_sub(WINDOW_SLOP_NS);
    let mut high = window
        .start_unix_ns
        .min(end_epoch)
        .saturating_add(WINDOW_SLOP_NS);
    if low > high {
        return Err("wall and monotonic window edges do not align".into());
    }
    let selected: Vec<_> = calls
        .iter()
        .filter(|call| call.start_ns >= window.start_unix_ns && call.end_ns <= window.end_unix_ns)
        .collect();
    if (!by_span && selected.len() != writes.len() * 2) || selected.iter().any(|call| !call.success)
    {
        return Err(format!(
            "expected two successful authority syncs per foreground write; {} calls for {} writes",
            selected.len(),
            writes.len()
        ));
    }
    let mut total = 0u64;
    let mut max_sync_ns = 0u64;
    let mut stalls = Vec::new();
    let mut extra_syncs = by_span.then(Vec::new);
    let groups = if by_span {
        span::assign(writes, &selected, &mut low, &mut high)?
    } else {
        let (pairs, _) = selected.as_chunks::<2>();
        pairs.iter().map(|pair| pair.to_vec()).collect()
    };
    for (write, group) in writes.iter().zip(&groups) {
        let pair = group.first().zip(group.last());
        let Some((first, last)) = pair.filter(|_| group.len() >= 2) else {
            return Err(format!(
                "write {} has fewer than two identified syncs",
                write.sequence
            ));
        };
        low = low.max(
            last.end_ns
                .saturating_sub(write.end_ns.saturating_add(TRACE_SLOP_NS)),
        );
        high = high.min(
            first
                .start_ns
                .saturating_add(TRACE_SLOP_NS)
                .saturating_sub(write.start_ns),
        );
        if low > high {
            return Err(format!(
                "no common clock alignment contains the syncs of write {}",
                write.sequence
            ));
        }
        let sum = group
            .iter()
            .map(|call| call.end_ns - call.start_ns)
            .try_fold(0u64, u64::checked_add)
            .ok_or_else(|| "sync duration sum overflow".to_owned())?;
        let service = write.end_ns - write.start_ns;
        let scope_ns = if by_span { service } else { write.durable_ns };
        if sum > scope_ns.saturating_add(2 * TRACE_SLOP_NS) {
            return Err(format!(
                "sync wall time exceeds {} of write {}",
                if by_span { "service" } else { "durable phase" },
                write.sequence
            ));
        }
        if group.len() > 2
            && let Some(extra) = &mut extra_syncs
        {
            extra.push(ExtraSyncs {
                sequence: write.sequence,
                calls: group.len(),
                write_service_ns: service,
                durable_ns: write.durable_ns,
                sync_wall_ns: sum,
            });
        }
        total = total
            .checked_add(sum)
            .ok_or_else(|| "total sync duration overflow".to_owned())?;
        let per_write_max = group
            .iter()
            .map(|call| call.end_ns - call.start_ns)
            .max()
            .unwrap_or(0);
        max_sync_ns = max_sync_ns.max(per_write_max);
        if write.durable_ns >= STALL_NS {
            stalls.push(Stall {
                cycle: write.cycle,
                sequence: write.sequence,
                durable_ns: write.durable_ns,
                sync_wall_ns: sum,
                durable_sync_wall_lower_ns: by_span
                    .then(|| sum.saturating_sub(service - write.durable_ns + 2 * TRACE_SLOP_NS)),
                durable_sync_wall_upper_ns: by_span.then(|| sum.min(write.durable_ns)),
                max_sync_ns: per_write_max,
                first_sync_unix_ns: first.start_ns,
                last_sync_end_unix_ns: last.end_ns,
                pressure: overlap(samples, first.start_ns, last.end_ns),
            });
        }
    }
    Ok(Joined {
        authority_syncs_in_window: selected.len(),
        authority_syncs_outside_window: calls.len() - selected.len(),
        epoch_low_ns: low,
        epoch_high_ns: high,
        max_sync_ns,
        sync_total_ns: total,
        window_pressure: overlap(samples, window.start_unix_ns, window.end_unix_ns),
        stalls,
        writes_with_extra_syncs: extra_syncs,
    })
}

fn overlap(samples: &[Sample], start: u64, end: u64) -> PressureOverlap {
    let mut answer = PressureOverlap::default();
    let first = samples
        .partition_point(|sample| sample.unix_ns <= start)
        .saturating_sub(1);
    for pair in samples[first..].windows(2) {
        let [left, right] = [&pair[0], &pair[1]];
        if left.unix_ns >= end {
            break;
        }
        let intersection = right
            .unix_ns
            .min(end)
            .saturating_sub(left.unix_ns.max(start));
        if intersection == 0 {
            continue;
        }
        let elapsed = right.monotonic_ns - left.monotonic_ns;
        let pct = |start: u64, stop: u64| (stop - start) as f64 * 100_000.0 / elapsed as f64;
        answer.covered_ns += intersection;
        answer.buckets += 1;
        include_max(&mut answer.max_gap_ns, elapsed);
        include_max(
            &mut answer.max_io_some_pct,
            pct(left.io_some_us, right.io_some_us),
        );
        include_max(
            &mut answer.max_io_full_pct,
            pct(left.io_full_us, right.io_full_us),
        );
        include_max(
            &mut answer.max_cpu_some_pct,
            pct(left.cpu_some_us, right.cpu_some_us),
        );
        include_max(
            &mut answer.max_device_in_flight,
            left.device_in_flight.max(right.device_in_flight),
        );
        answer.device_writes_in_overlapping_buckets += right.device_writes - left.device_writes;
        if let Some(delta) = right.device_write_ms.checked_sub(left.device_write_ms) {
            answer.device_write_ms_in_overlapping_buckets += delta;
        } else {
            answer.device_write_ms_omitted_buckets += 1;
        }
    }
    answer
}

fn include_max<T: Copy + PartialOrd>(slot: &mut Option<T>, value: T) {
    if slot.is_none_or(|prior| value > prior) {
        *slot = Some(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(start_ns: u64, end_ns: u64) -> SyncCall {
        SyncCall {
            start_ns,
            end_ns,
            success: true,
        }
    }

    fn sample(unix_ns: u64, full: u64) -> Sample {
        Sample {
            unix_ns,
            monotonic_ns: unix_ns,
            read_ns: 100,
            io_some_us: full,
            io_full_us: full,
            cpu_some_us: 0,
            device_writes: full,
            device_write_ms: full,
            device_active_ms: full,
            device_in_flight: 2,
        }
    }

    #[test]
    fn joins_ordered_calls_and_reports_host_pressure_on_a_stall() {
        let window = Window {
            start_unix_ns: 200_000_000,
            end_unix_ns: 600_000_000,
            duration_ns: 400_000_000,
        };
        let writes = [WriteSpan {
            cycle: 0,
            sequence: 11,
            start_ns: 50_000_000,
            end_ns: 300_000_000,
            durable_ns: 210_000_000,
        }];
        let calls = [
            call(150_000_000, 175_000_000),
            call(280_000_000, 420_000_000),
            call(425_000_000, 480_000_000),
            call(620_000_000, 655_000_000),
        ];
        let samples = [
            sample(200_000_000, 10),
            sample(400_000_000, 50_010),
            sample(600_000_000, 150_010),
        ];
        let joined = join(window, &writes, &calls, &samples, false).unwrap();
        assert_eq!(joined.authority_syncs_outside_window, 2);
        assert_eq!(joined.sync_total_ns, 195_000_000);
        assert_eq!(joined.window_pressure.covered_ns, 400_000_000);
        let stall = &joined.stalls[0];
        assert_eq!(stall.sequence, 11);
        assert_eq!(stall.pressure.covered_ns, 200_000_000);
        assert_eq!(stall.pressure.max_io_full_pct, Some(50.0));
        assert_eq!(stall.pressure.buckets, 2);
    }

    #[test]
    fn refuses_plausible_counts_without_timestamp_containment() {
        let window = Window {
            start_unix_ns: 200_000_000,
            end_unix_ns: 600_000_000,
            duration_ns: 400_000_000,
        };
        let writes = [WriteSpan {
            cycle: 0,
            sequence: 1,
            start_ns: 50_000_000,
            end_ns: 60_000_000,
            durable_ns: 10_000_000,
        }];
        let calls = [
            call(280_000_000, 282_000_000),
            call(284_000_000, 288_000_000),
        ];
        let error = join(window, &writes, &calls, &[], false).err().unwrap();
        assert!(error.contains("no common clock alignment"));
        assert!(join(window, &writes, &calls[..1], &[], false).is_err());
    }

    #[test]
    fn omits_a_device_write_time_discontinuity_without_erasing_psi() {
        let mut samples = [sample(200_000_000, 10), sample(300_000_000, 10_010)];
        samples[0].device_write_ms = 4_294_591_865;
        samples[1].device_write_ms = 4_480_922;
        let observed = overlap(&samples, 200_000_000, 300_000_000);
        assert_eq!(observed.device_write_ms_omitted_buckets, 1);
        assert_eq!(observed.device_write_ms_in_overlapping_buckets, 0);
        assert_eq!(observed.max_io_full_pct, Some(10.0));
        assert_eq!(observed.covered_ns, 100_000_000);
    }
}
