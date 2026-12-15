use super::{Counts, GoalError, NONQUALIFICATION, Report, RunRow, TOOL, Workload};
use crate::bench_server::{protocol, runner::CHECK_IDS};

fn invalid() -> GoalError {
    GoalError::Invalid("inconsistent bench-server baseline evidence".into())
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn rate(observed: f64, n: u64, seconds: f64) -> bool {
    let expected = n as f64 / seconds;
    observed.is_finite() && expected.is_finite() && (observed - expected).abs() <= expected * 1e-10
}

fn validate_run(row: &RunRow, work: &Workload) -> Result<Counts, GoalError> {
    if row.clients != work.clients
        || row.concurrency != work.clients
        || row.operations != work.operations
        || row.checks.len() != CHECK_IDS.len()
        || row.commits > work.total_commits() as u64
        || row.logical_payload_bytes != row.commits * work.payload_bytes as u64
        || row.measured_seconds < 0.0
        || row.readiness_seconds < 0.0
    {
        return Err(invalid());
    }
    let mut counts = Counts::default();
    for (id, check) in CHECK_IDS.iter().zip(&row.checks) {
        if *id != check.id {
            return Err(invalid());
        }
        counts.checks += 1;
        match check.status.as_str() {
            "passed" if check.passed > 0 && check.failed == 0 => counts.passed += 1,
            "failed" if check.failed > 0 => counts.failed += 1,
            "unchecked" if check.failed == 0 && check.passed == 0 => counts.unchecked += 1,
            _ => return Err(invalid()),
        }
    }
    let passed = counts.passed == counts.checks;
    if row.counts != counts || row.status != if passed { "passed" } else { "failed" } {
        return Err(invalid());
    }
    if !passed {
        return Ok(counts);
    }
    let store = row.store.as_ref().ok_or_else(invalid)?;
    let recovery = row.recovery.as_ref().ok_or_else(invalid)?;
    let n = work.total_commits() as u64;
    if !row.errors.is_empty()
        || row.commits != n
        || row.measured_seconds <= 0.0
        || !rate(row.committed_txns_per_s, n, row.measured_seconds)
        || !rate(
            row.payload_bytes_per_s,
            work.logical_bytes(),
            row.measured_seconds,
        )
        || !hex(&store.store_id, 32)
        || store.events != n
        || store.head != n
        || store.logical_payload_bytes != work.logical_bytes()
        || store.file_bytes == 0
        || store.stored_frame_bytes == 0
        || !recovery.acked_prefix_present
        || recovery.acked_commits != n
        || recovery.restored_head != n
        || recovery.recover_seconds < 0.0
        || recovery.restart_seconds < recovery.recover_seconds
    {
        return Err(invalid());
    }
    let samples = [
        ("commit", n),
        ("pin", n * 2),
        ("point", 3 * n - work.clients as u64),
        ("feed", n),
        ("info", (work.clients * work.operations.div_ceil(8)) as u64),
    ];
    if row.latencies.len() != samples.len() {
        return Err(invalid());
    }
    for (op, count) in samples {
        let latency = row
            .latencies
            .iter()
            .find(|l| l.op == op)
            .ok_or_else(invalid)?;
        if latency.count != count
            || latency.p50_us > latency.p95_us
            || latency.p95_us > latency.p99_us
            || latency.p99_us > latency.max_us
        {
            return Err(invalid());
        }
    }
    Ok(counts)
}

pub(super) fn evidence(report: &Report, work: &Workload) -> Result<(), GoalError> {
    if report.tool != TOOL
        || !(1..=8).contains(&report.group_size)
        || (report.schema == super::V1 && report.group_size != 1)
        || report.nonqualification != NONQUALIFICATION
        || !hex(&report.binary.sha256, 64)
        || report.binary.bytes == 0
        || report.protocol.max_request_bytes != protocol::MAX_REQUEST_BYTES
        || report.protocol.max_response_bytes != protocol::MAX_RESPONSE_BYTES
        || report.protocol.max_clients != 64
        || report.workload.commits != work.total_commits() as u64
        || report.workload.logical_payload_bytes != work.logical_bytes()
        || report.runs.len() != 2
    {
        return Err(invalid());
    }
    let mut total = Counts::default();
    for mode in ["serial", "concurrent"] {
        let row = report
            .runs
            .iter()
            .find(|r| r.mode == mode)
            .ok_or_else(invalid)?;
        let counts = validate_run(row, work)?;
        if let Some(p) = &row.publication {
            if report.schema == super::V1 || !p.valid(work, report.group_size) {
                return Err(invalid());
            }
        } else if report.group_size > 1 && row.status == "passed" {
            return Err(invalid());
        }
        total.checks += counts.checks;
        total.passed += counts.passed;
        total.failed += counts.failed;
        total.unchecked += counts.unchecked;
    }
    let passed = total.checks == total.passed;
    if report.counts != total
        || report.status != if passed { "passed" } else { "failed" }
        || (passed && !report.failures.is_empty())
    {
        return Err(invalid());
    }
    Ok(())
}
