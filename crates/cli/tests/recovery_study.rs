mod common;

use std::fs;
use std::process::Command;

use serde_json::{Value, json};

fn study_binary() -> &'static str {
    env!("CARGO_BIN_EXE_qoredb-recovery-study")
}

fn run_study(args: &[&str]) -> std::process::Output {
    Command::new(study_binary())
        .args(args)
        .output()
        .expect("run recovery study")
}

fn json(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "study stdout was not JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn small_study_runs_both_modes_clean_and_real_sigkill_controls() {
    let temp = tempfile::tempdir().expect("tempdir");
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let output = run_study(&[
        "--sizes",
        "1",
        "--batches",
        "8",
        "--entities",
        "8",
        "--repeats",
        "2",
        "--base",
        base.to_str().expect("utf-8 path"),
        "--cleanup",
    ]);
    assert!(
        output.status.success(),
        "study failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["claim"], "none");
    assert_eq!(report["not_an_slo"], true);
    assert_eq!(report["ok"], true);
    assert_eq!(report["controls"]["clean_no_callback"], true);
    assert_eq!(report["controls"]["killed_scan_full_repair"], true);
    assert_eq!(report["controls"]["killed_quick_zero_callback"], true);
    assert_eq!(
        report["controls"]["fresh_prefix_staging_zero_callback"],
        true
    );
    assert_eq!(report["controls"]["handoff_signal9_or_clean_exit"], true);
    assert_eq!(report["controls"]["oracles"], true);

    assert_eq!(report["repeat_order"], json!([0, 1]));
    assert_eq!(
        report["limits"]["per_case_handshake_timeout_ms"],
        json!(30_000)
    );
    for repeat in 0..2 {
        let repeat_report = &report["sizes"][0]["repeats"][repeat];
        let first = if repeat == 0 {
            "scan"
        } else {
            "allocator_snapshot"
        };
        let second = if repeat == 0 {
            "allocator_snapshot"
        } else {
            "scan"
        };
        for phase in ["clean", "kill", "staging"] {
            assert_eq!(
                repeat_report["launch_order"][phase],
                json!([first, second]),
                "repeat {repeat} {phase} launch order"
            );
        }
        let variants = repeat_report["variants"]
            .as_array()
            .expect("variants array");
        assert_eq!(variants.len(), 6);
        let names: Vec<&str> = variants
            .iter()
            .map(|variant| variant["name"].as_str().expect("stable variant name"))
            .collect();
        let expected_names = if repeat == 0 {
            vec![
                "scan_clean",
                "allocator_snapshot_clean",
                "scan_kill",
                "allocator_snapshot_kill",
                "scan_staging",
                "allocator_snapshot_staging",
            ]
        } else {
            vec![
                "allocator_snapshot_clean",
                "scan_clean",
                "allocator_snapshot_kill",
                "scan_kill",
                "allocator_snapshot_staging",
                "scan_staging",
            ]
        };
        assert_eq!(names, expected_names, "repeat {repeat} true launch order");
        for variant in variants {
            assert_eq!(variant["eligible"], true, "{variant}");
            assert_eq!(variant["oracle"]["ok"], true, "{variant}");
            assert_eq!(variant["store"]["logical_payload_bytes"], 1_048_576);
            assert_eq!(variant["recovered_cut"]["head"], 8);
            assert_eq!(variant["recovered_cut"]["events"], 8);
            assert_eq!(variant["handoff"]["deadline_ms"], 30_000);
            let callbacks = variant["controls"]["repair_callback"]
                .as_u64()
                .expect("callback count");
            match (
                variant["mode"].as_str().unwrap(),
                variant["behavior"].as_str().unwrap(),
            ) {
                ("scan" | "allocator_snapshot", "clean") => assert_eq!(callbacks, 0),
                ("scan", "kill") => assert!(callbacks > 0, "Scan SIGKILL must run full repair"),
                ("allocator_snapshot", "kill") => assert_eq!(callbacks, 0),
                ("scan" | "allocator_snapshot", "staging") => assert_eq!(callbacks, 0),
                other => panic!("unexpected variant {other:?}"),
            }
            if variant["behavior"] == "kill" || variant["behavior"] == "staging" {
                assert_eq!(variant["handoff"]["exit_signal"], 9);
                assert_eq!(variant["handoff"]["bounded"], true);
                assert_eq!(variant["fault_window"]["writer_held_at_handoff"], true);
            }
            assert_eq!(
                variant["oracle"]["expected_digest"], variant["oracle"]["observed_digest"],
                "stable encoded input digest must match without using store_id"
            );
            assert_eq!(variant["oracle"]["retry_sequence"], 8);
            assert_eq!(variant["oracle"]["probe_sequence"], 9);
        }
        let comparison = &repeat_report["comparison"];
        assert_eq!(comparison["eligible"], true);
        assert!(comparison["faster"].is_string());
    }
    assert_eq!(report["sizes"][0]["summary"]["rank"]["withheld"], false);
    assert_eq!(report["cleanup"]["workspace_removed"], true);
    assert_eq!(
        fs::read_dir(&base).expect("read base").count(),
        0,
        "cleanup must leave the invocation base empty"
    );
}

#[test]
fn help_documents_default_sizes_and_the_exact_command() {
    let output = run_study(&["--help"]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("--sizes 1,8,64"));
    assert!(text.contains("--repeats 5"));
    assert!(text.contains("--bin qoredb-recovery-study"));
    assert!(text.contains("claim \"none\""));
}

#[test]
fn rejects_unknown_options_before_creating_roots() {
    let temp = tempfile::tempdir().expect("tempdir");
    let output = run_study(&["--base", temp.path().to_str().unwrap(), "--wat"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}
