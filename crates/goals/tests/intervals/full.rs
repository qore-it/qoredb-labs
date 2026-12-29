use crate::support::{OFFERED, RATE, SECOND, Trial, inventory_bytes, rows, sweep, verify_cli};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::fs;

fn run_checked(
    inventory: &std::path::Path,
    inventory_pin: &str,
    trace: &std::path::Path,
    trace_pin: &str,
    code: i32,
) -> Value {
    let output = verify_cli(inventory, inventory_pin, trace, trace_pin);
    assert_eq!(
        output.status.code(),
        Some(code),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "report path wrote stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["trace_sha256"], trace_pin);
    assert_eq!(report["inventory_sha256"], inventory_pin);
    println!(
        "{}",
        json!({"synthetic_trial":report["status"],"inventory":inventory_pin,
        "trace":trace_pin,"report":sha256_hex(&output.stdout),"nonfitting_windows":report["nonfitting_windows"]})
    );
    report
}

fn assert_synthetic_limits(report: &Value) {
    assert_eq!(report["source"], "synthetic");
    assert_eq!(report["offered"], OFFERED);
    assert_eq!(report["hardware_verified"], false);
    assert_eq!(report["qualification_evidence"], false);
    assert_eq!(report["deployment_authorized"], false);
    assert_eq!(report["promotion"], false);
    assert_eq!(report["power_loss_verified"], false);
    assert_eq!(report["implementation_admitted"], false);
    assert_eq!(report["unverified_mandatory_checks"], 49);
}

#[test]
fn complete_sweeps_distinguish_fit_late_reply_and_censored_work() {
    let dir = tempfile::tempdir().unwrap();
    let inventory = inventory_bytes();
    let inventory_pin = sha256_hex(&inventory);
    let inventory_path = dir.path().join("inventory.json");
    fs::write(&inventory_path, &inventory).unwrap();

    let trace_path = dir.path().join("trace.jsonl");
    let valid = sweep(&trace_path, &inventory_pin, Trial::Fit);
    let fit = run_checked(&inventory_path, &inventory_pin, &trace_path, &valid.pin, 0);
    assert_synthetic_limits(&fit);
    assert_eq!(fit["status"], "timing_fit_only");
    assert_eq!(fit["acknowledged"], OFFERED);
    assert_eq!(fit["refused"], 0);
    assert_eq!(fit["incomplete"], 0);
    assert_eq!(fit["nonfitting_windows"], 0);

    let windows = fit["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 60);
    let controls = rows();
    let mut offered = 0u64;
    let mut occupancy_seen = 0usize;
    for (index, (window, report)) in controls.iter().zip(windows).enumerate() {
        assert_eq!(report["row"], index);
        assert_eq!(report["label"], window.label);
        assert_eq!(report["pending"], window.pending);
        assert_eq!(report["late"], window.late);
        assert_eq!(report["offered"], window.count);
        assert_eq!(report["acknowledged"], window.count);
        assert_eq!(report["refused"], 0);
        assert_eq!(report["incomplete"], 0);
        assert_eq!(report["fits"], true, "window {index}");
        assert_eq!(report["reasons"], json!([]));
        offered += report["offered"].as_u64().unwrap();
        if window.label == "occupancy" {
            occupancy_seen += 1;
            assert_eq!(report["primary_starts"], 29_314);
            assert_eq!(report["primary_bytes"], 754_718_720u64);
            assert!(report["charge"].is_null());
        } else {
            assert!(report["charge"].is_object());
            assert!(report["charge"]["elapsed_margin_ns"].as_i64().unwrap() >= 0);
            assert!(report["charge"]["cpu_margin_ns"].as_i64().unwrap() >= 0);
        }
        if window.count > 1 {
            assert!(report["last_end_ns"].as_u64().unwrap() <= SECOND);
            assert!(report["busiest_ns"].as_u64().unwrap() <= 800_000_000);
            let peak = report["peak_outstanding"].as_array().unwrap();
            assert_eq!(peak.len(), 3);
            assert!(peak.iter().all(|value| value.as_u64().unwrap() <= 4));
        }
    }
    assert_eq!(offered, OFFERED);
    assert_eq!(occupancy_seen, 4);

    let first = &windows[0];
    assert_eq!(first["charge"]["budget_ns"], 120_832);
    assert_eq!(first["charge"]["elapsed_ns"], 48_098);
    assert_eq!(first["charge"]["cpu_ns"], 67_499);
    assert_eq!(first["charge"]["elapsed_margin_ns"], 72_734);
    assert_eq!(first["charge"]["cpu_margin_ns"], 415_829);
    assert_eq!(first["observed_elapsed_ns"], 3_007);
    assert_eq!(first["observed_cpu_ns"], 1_000);
    assert_eq!(first["p99_ns"], 3_007);
    assert_eq!(first["max_ns"], 3_007);
    assert_eq!(first["worst_seq"], 0);
    assert_eq!(first["device_busy_ns"], json!([3_000, 0, 1_000]));
    assert_eq!(first["peak_outstanding"], json!([1, 0, 1]));
    assert_eq!(first["primary_starts"], 3);
    assert_eq!(first["primary_bytes"], 30_720 + 28_672 + 2_048);

    let occupancy = &windows[56];
    assert_eq!(occupancy["label"], "occupancy");
    assert_eq!(occupancy["offered"], RATE);
    assert_eq!(occupancy["primary_starts"], 29_314);
    assert_eq!(occupancy["primary_bytes"], 754_718_720u64);
    assert_eq!(occupancy["observed_elapsed_ns"], 29_385_191);
    assert_eq!(occupancy["last_end_ns"], 999_923_408);
    assert_eq!(occupancy["busiest_ns"], 29_314_000);

    let negative = sweep(&trace_path, &inventory_pin, Trial::Late);
    assert_eq!(
        negative.bytes,
        valid.bytes - valid.first_line as u64 + negative.first_line as u64
    );
    assert_ne!(negative.pin, valid.pin);
    let refuted = run_checked(
        &inventory_path,
        &inventory_pin,
        &trace_path,
        &negative.pin,
        3,
    );
    assert_synthetic_limits(&refuted);
    assert_eq!(refuted["status"], "timing_refuted");
    assert_eq!(refuted["acknowledged"], OFFERED);
    assert_eq!(refuted["refused"], 0);
    assert_eq!(refuted["incomplete"], 0);
    assert_eq!(refuted["nonfitting_windows"], 1);
    let refuted_windows = refuted["windows"].as_array().unwrap();
    assert_eq!(refuted_windows.len(), 60);
    assert_eq!(refuted_windows[0]["fits"], false);
    assert_eq!(refuted_windows[0]["reasons"], json!(["observed_elapsed"]));
    assert_eq!(refuted_windows[0]["observed_elapsed_ns"], 120_833);
    assert_eq!(refuted_windows[0]["max_ns"], 120_833);
    assert_eq!(refuted_windows[0]["charge"]["elapsed_ns"], 48_098);
    assert_eq!(
        refuted_windows[0]["charge"]["elapsed_margin_ns"].as_i64(),
        Some(-1)
    );
    for (index, window) in refuted_windows.iter().enumerate().skip(1) {
        assert_eq!(window["fits"], true, "unmodified window {index}");
    }
    let dropped = sweep(&trace_path, &inventory_pin, Trial::Lost);
    let incomplete = run_checked(
        &inventory_path,
        &inventory_pin,
        &trace_path,
        &dropped.pin,
        3,
    );
    assert_synthetic_limits(&incomplete);
    assert_eq!(incomplete["status"], "incomplete");
    assert_eq!(incomplete["refused"], 1);
    assert_eq!(incomplete["incomplete"], 1);
    assert_eq!(incomplete["acknowledged"], OFFERED - 2);
    assert_eq!(incomplete["nonfitting_windows"], 2);
    let mismatch = verify_cli(&inventory_path, &inventory_pin, &trace_path, &valid.pin);
    assert_eq!(mismatch.status.code(), Some(1));
    assert!(mismatch.stdout.is_empty());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("trace pin differs"));
}
