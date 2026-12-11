use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Result;
use super::correlate::{Joined, Window};
use super::trace::SyncCall;

const FILE_BYTES: u64 = 64 * 1024 * 1024;
const OP_BYTES: u64 = 256 * 1024;
const INTERVAL_US: u64 = 8_000;
const MAX_OFFERS: u64 = 2048;
const EDGE_NS: u64 = 100_000;

#[derive(Deserialize)]
pub struct Receipt {
    pub file: PathBuf,
    prepared_file_bytes: u64,
    op_bytes: u64,
    interval_us: u64,
    planned: u64,
    started_in_window: u64,
    completed_in_window: u64,
    completed_payload_bytes: u64,
    plan: Plan,
    foreground_terminal_ns: u64,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Plan {
    horizon_ns: u64,
}

#[derive(Debug, Serialize)]
pub struct Exposure {
    pub planned: u64,
    pub started_in_window: u64,
    pub completed_in_window: u64,
    pub completed_payload_bytes: u64,
    pub reported_before_nominal_horizon: u64,
    pub nominal_horizon_ns: u64,
    pub credited_cutoff_ns: u64,
    pub trace_nominal_lower: usize,
    pub trace_nominal_upper: usize,
    pub trace_completions_lower: usize,
    pub trace_completions_upper: usize,
    pub trace_syncs_including_setup: usize,
    pub delivery_admissible: bool,
}

pub fn verify(
    arm: &str,
    receipt: &Receipt,
    evidence: &Path,
    offer_span_us: u64,
    window: Window,
    clock: &Joined,
    calls: &[SyncCall],
) -> Result<Exposure> {
    let planned = (offer_span_us / INTERVAL_US).min(MAX_OFFERS);
    let nominal_ns = offer_span_us.saturating_mul(1_000);
    if !matches!(arm, "on" | "off")
        || receipt.file.parent() != evidence.parent()
        || receipt.file == evidence
        || receipt
            .file
            .file_name()
            .is_none_or(|name| name == "store.qdb")
        || receipt.prepared_file_bytes != FILE_BYTES
        || receipt.op_bytes != OP_BYTES
        || receipt.interval_us != INTERVAL_US
        || receipt.planned != planned
        || receipt.plan.horizon_ns != nominal_ns
        || receipt.foreground_terminal_ns == 0
        || receipt.foreground_terminal_ns > window.duration_ns
        || !(1..=MAX_OFFERS).contains(&planned)
        || receipt.started_in_window > planned
        || receipt.completed_in_window > receipt.started_in_window
        || receipt.completed_payload_bytes != receipt.completed_in_window * OP_BYTES
        || receipt.error.is_some()
    {
        return Err("invalid competing-writer path, workload or receipt".into());
    }
    if calls.is_empty() || calls.iter().any(|call| !call.success) {
        return Err("missing or unsuccessful competing-file sync".into());
    }

    let first_certain = clock.epoch_high_ns.saturating_add(EDGE_NS);
    let (nominal_lower, nominal_upper) = bounds(calls, clock, nominal_ns);
    let credited_cutoff_ns = nominal_ns.min(receipt.foreground_terminal_ns);
    let (lower, upper) = bounds(calls, clock, credited_cutoff_ns);
    if !calls.iter().any(|call| call.end_ns <= first_certain) {
        return Err("competing file lacks a traced setup sync before the window".into());
    }
    if arm == "off" {
        if receipt.started_in_window != 0 || receipt.completed_in_window != 0 || nominal_upper != 0
        {
            return Err("load-off control reported or traced an active writer".into());
        }
    } else if !(nominal_lower as u64..=nominal_upper as u64).contains(&receipt.completed_in_window)
    {
        return Err(format!(
            "competing-writer nominal completion count {} is outside traced bounds {nominal_lower}..={nominal_upper}",
            receipt.completed_in_window
        ));
    }
    let credited = receipt.completed_in_window.min(lower as u64);
    Ok(Exposure {
        planned,
        started_in_window: receipt.started_in_window,
        completed_in_window: credited,
        completed_payload_bytes: credited * OP_BYTES,
        reported_before_nominal_horizon: receipt.completed_in_window,
        nominal_horizon_ns: nominal_ns,
        credited_cutoff_ns,
        trace_nominal_lower: nominal_lower,
        trace_nominal_upper: nominal_upper,
        trace_completions_lower: lower,
        trace_completions_upper: upper,
        trace_syncs_including_setup: calls.len(),
        delivery_admissible: arm == "off" || credited >= planned.div_ceil(2),
    })
}

fn bounds(calls: &[SyncCall], clock: &Joined, cutoff_ns: u64) -> (usize, usize) {
    let first_possible = clock.epoch_low_ns.saturating_sub(EDGE_NS);
    let first_certain = clock.epoch_high_ns.saturating_add(EDGE_NS);
    let last_certain = clock
        .epoch_low_ns
        .saturating_add(cutoff_ns)
        .saturating_sub(EDGE_NS);
    let last_possible = clock
        .epoch_high_ns
        .saturating_add(cutoff_ns)
        .saturating_add(EDGE_NS);
    let lower = calls
        .iter()
        .filter(|call| call.start_ns >= first_certain && call.end_ns <= last_certain)
        .count();
    let upper = calls
        .iter()
        .filter(|call| call.start_ns >= first_possible && call.end_ns <= last_possible)
        .count();
    (lower, upper)
}

#[cfg(test)]
mod tests {
    use super::super::correlate::PressureOverlap;
    use super::*;

    fn call(start_ns: u64, end_ns: u64) -> SyncCall {
        SyncCall {
            start_ns,
            end_ns,
            success: true,
        }
    }

    #[test]
    fn requires_the_traced_load_and_withholds_post_window_completions() {
        let mut receipt = Receipt {
            file: "/tmp/a/competitor.bin".into(),
            prepared_file_bytes: FILE_BYTES,
            op_bytes: OP_BYTES,
            interval_us: INTERVAL_US,
            planned: 2,
            started_in_window: 2,
            completed_in_window: 1,
            completed_payload_bytes: OP_BYTES,
            plan: Plan {
                horizon_ns: 16_000_000,
            },
            foreground_terminal_ns: 20_500_000,
            error: None,
        };
        let window = Window {
            start_unix_ns: 1_000_000_000,
            end_unix_ns: 1_022_000_000,
            duration_ns: 22_000_000,
        };
        let clock = Joined {
            authority_syncs_in_window: 2,
            authority_syncs_outside_window: 0,
            epoch_low_ns: 1_000_000_000,
            epoch_high_ns: 1_000_000_000,
            max_sync_ns: 0,
            sync_total_ns: 0,
            window_pressure: PressureOverlap::default(),
            stalls: Vec::new(),
            writes_with_extra_syncs: None,
        };
        let calls = [
            call(980_000_000, 995_000_000),
            call(1_001_000_000, 1_006_000_000),
            call(1_010_000_000, 1_020_000_000),
        ];
        let verify_as = |arm: &str, receipt: &Receipt, calls: &[SyncCall]| {
            verify(
                arm,
                receipt,
                Path::new("/tmp/a/evidence.ndjson"),
                16_000,
                window,
                &clock,
                calls,
            )
        };
        let exposure = verify_as("on", &receipt, &calls).unwrap();
        assert_eq!(exposure.trace_completions_upper, 1);
        assert!(exposure.delivery_admissible);
        receipt.foreground_terminal_ns = 5_000_000;
        let clipped = verify_as("on", &receipt, &calls).unwrap();
        assert_eq!(clipped.reported_before_nominal_horizon, 1);
        assert_eq!(clipped.completed_in_window, 0);
        assert!(!clipped.delivery_admissible);
        receipt.completed_in_window = 2;
        receipt.completed_payload_bytes *= 2;
        assert!(verify_as("on", &receipt, &calls).is_err());
        receipt.completed_in_window = 0;
        receipt.completed_payload_bytes = 0;
        receipt.started_in_window = 0;
        assert!(verify_as("off", &receipt, &calls).is_err());
        assert!(verify_as("off", &receipt, &calls[..1]).is_ok());
    }
}
