//! Human-readable report summary.

use std::path::Path;

use super::{NONQUALIFICATION, Report, RunRow, commit_p95};

pub fn print_human(report: &Report, path: &Path) {
    println!(
        "bench-server {}: {} commits x {} generated payload bytes; {} checks ({} failed, {} unchecked)",
        report.status,
        report.workload.commits,
        report.workload.payload_bytes,
        report.counts.checks,
        report.counts.failed,
        report.counts.unchecked
    );
    for run in &report.runs {
        println!(
            "  {} {} clients at concurrency {} ({} commits): {:.1} txn/s, {:.0} payload B/s; commit p50/p95/p99/max {:.2}/{:.2}/{:.2}/{:.2} ms; ready {:.3} s",
            run.mode,
            run.clients,
            run.concurrency,
            run.commits,
            run.committed_txns_per_s,
            run.payload_bytes_per_s,
            micros_to_ms(commit_p50(run)),
            micros_to_ms(commit_p95(run)),
            micros_to_ms(commit_p99(run)),
            micros_to_ms(commit_max(run)),
            run.readiness_seconds
        );
        if let Some(store) = &run.store {
            println!(
                "    store {} logical payload bytes, {} stored frame bytes, {} file bytes (head {})",
                store.logical_payload_bytes, store.stored_frame_bytes, store.file_bytes, store.head
            );
        }
        if let Some(p) = &run.publication {
            println!(
                "    {} positions in {} durable commits; {} shared ({} positions), largest group {}/{}",
                p.positions,
                p.durable_commits,
                p.shared_commits,
                p.shared_positions,
                p.largest_group,
                p.group_size
            );
        }
        if let Some(recovery) = &run.recovery {
            println!(
                "    recovery {:.3} s, serving again {:.3} s, acked prefix preserved: {} ({} commits)",
                recovery.recover_seconds,
                recovery.restart_seconds,
                recovery.acked_prefix_present,
                recovery.acked_commits
            );
        }
    }
    if let Some(comparison) = &report.comparison {
        println!(
            "  concurrent vs serial: {} permille txn rate, {} permille payload rate, {} permille commit p95",
            option(comparison.txn_rate_permille),
            option(comparison.payload_rate_permille),
            option(comparison.commit_p95_us_permille)
        );
    }
    if let Some(baseline) = &report.baseline {
        println!(
            "  against {} ({}):",
            baseline.artifact.path, baseline.status
        );
        for mode in &baseline.modes {
            println!(
                "    {} {} permille txn rate, {} permille payload rate, {} permille commit p95",
                mode.mode,
                option(mode.committed_txns_per_s_permille),
                option(mode.payload_bytes_per_s_permille),
                option(mode.commit_p95_us_permille)
            );
        }
    }
    println!("  binary sha256 {}", report.binary.sha256);
    println!("  report {}", path.display());
    println!("  {NONQUALIFICATION}");
    for failure in report.failures.iter().take(20) {
        println!("  {failure}");
    }
}

fn option(value: Option<i64>) -> String {
    value.map_or_else(|| "n/a".into(), |value| value.to_string())
}

fn commit_p50(run: &RunRow) -> u64 {
    run.latencies
        .iter()
        .find(|row| row.op == "commit")
        .map(|row| row.p50_us)
        .unwrap_or(0)
}

fn commit_p99(run: &RunRow) -> u64 {
    run.latencies
        .iter()
        .find(|row| row.op == "commit")
        .map(|row| row.p99_us)
        .unwrap_or(0)
}

fn commit_max(run: &RunRow) -> u64 {
    run.latencies
        .iter()
        .find(|row| row.op == "commit")
        .map(|row| row.max_us)
        .unwrap_or(0)
}

fn micros_to_ms(micros: u64) -> f64 {
    micros as f64 / 1000.0
}
