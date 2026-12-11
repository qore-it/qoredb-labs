mod common;

use std::fs;
use std::process::Command;

use serde_json::Value;

fn study_binary() -> &'static str {
    env!("CARGO_BIN_EXE_qoredb-mixed-study")
}

fn run_study(args: &[&str]) -> std::process::Output {
    Command::new(study_binary())
        .args(args)
        .output()
        .expect("run mixed study")
}

fn scratch() -> tempfile::TempDir {
    let base = std::path::Path::new("/tmp/opencode");
    fs::create_dir_all(base).expect("create /tmp/opencode scratch base");
    tempfile::Builder::new()
        .prefix("qoredb-mixed-test-")
        .tempdir_in(base)
        .expect("scratch under /tmp/opencode")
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

fn small_args(base: &str, repeats: &str) -> Vec<String> {
    [
        "--initial-mib",
        "1",
        "--initial-batches",
        "64",
        "--entities",
        "8",
        "--paced-cycles",
        "16",
        "--paced-interval-us",
        "20000",
        "--burst-cycles",
        "4",
        "--repeats",
        repeats,
        "--base",
        base,
        "--cleanup",
    ]
    .iter()
    .map(|value| value.to_string())
    .collect()
}

#[test]
fn small_matrix_runs_four_cells_with_counterbalance_and_oracles() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let args = small_args(base.to_str().unwrap(), "2");
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_study(&arg_refs);
    assert!(
        output.status.success(),
        "study failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["claim"], "none");
    assert_eq!(report["not_an_slo"], true);
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["controls"][0]["name"], "all_cells_completed");
    assert_eq!(report["cleanup"]["workspace_removed"], true);
    assert_eq!(
        fs::read_dir(&base).expect("read base").count(),
        0,
        "cleanup must leave the invocation base empty"
    );

    let expected_first = "scan_maintenance_off";
    let expected_second = "scan_maintenance_on";
    assert_eq!(report["repeats"][0]["launch_order"][0], expected_first);
    assert_eq!(report["repeats"][1]["launch_order"][0], expected_second);
    assert_eq!(
        report["repeats"][1]["launch_order"][1],
        "allocator_snapshot_maintenance_off"
    );
    assert_eq!(report["repeats"].as_array().unwrap().len(), 2);

    for repeat in 0..2 {
        let cells = report["repeats"][repeat]["cells"].as_array().unwrap();
        assert_eq!(cells.len(), 4);
        for cell in cells {
            let value = &cell["value"];
            assert_eq!(value["eligible"], true, "{value}");
            assert_eq!(value["correctness_ok"], true, "{value}");
            assert_eq!(value["goals_met"], true, "{value}");
            assert_eq!(value["accounting_ok"], true, "{value}");
            assert_eq!(value["oracle"]["ok"], true, "{value}");
            let committed = value["committed"]["writes"].as_u64().unwrap();
            assert_eq!(value["oracle"]["head"], 64 + committed, "{value}");
            assert!(committed >= 16, "paced writes must all commit: {value}");
            assert_eq!(value["store"]["recovery_mode"], value["mode"]);
            assert_eq!(value["counters"]["write"]["attempted"], 20, "{value}");
            assert_eq!(value["read_verification"]["feed_mismatch"], 0);
            assert_eq!(value["read_verification"]["latest_mismatch"], 0);
            assert_eq!(value["read_verification"]["temporal_mismatch"], 0);
            assert_eq!(value["read_verification"]["range_mismatch"], 0);
            assert_eq!(value["bytes"]["device_bytes"], Value::Null);
            assert_eq!(value["bytes"]["cgroup_io_bytes"], Value::Null);
            assert!(value["evidence"]["lines"].as_u64().unwrap() > 0, "{value}");
            assert_eq!(value["root_removed"], true);
            if value["maintenance"] == "maintenance_on" {
                assert!(value["maintenance_progress"]["ticks"].as_u64().unwrap() > 0);
                assert!(value["maintenance_progress"]["pages"].as_u64().unwrap() > 0);
            } else {
                assert_eq!(value["maintenance_progress"]["ticks"], 0);
            }
        }
        let comparisons = report["repeats"][repeat]["comparisons"].as_array().unwrap();
        assert_eq!(comparisons.len(), 4);
        for comparison in comparisons {
            assert_eq!(comparison["eligible"], true, "{comparison}");
            assert!(comparison["faster"].is_string());
        }
    }
    let ranks = &report["summary"]["ranks"];
    for name in [
        "scan_vs_allocator_snapshot_maintenance_off",
        "scan_vs_allocator_snapshot_maintenance_on",
        "maintenance_off_vs_on_scan",
        "maintenance_off_vs_on_allocator_snapshot",
    ] {
        assert!(ranks[name]["winner"].is_string(), "{ranks}");
    }
}

#[test]
fn burst_overflow_refusals_are_captured_without_breaking_paced_goals() {
    let temp = scratch();
    let base = temp.path().join("base");
    fs::create_dir(&base).expect("base dir");
    let args = [
        "--initial-mib",
        "1",
        "--initial-batches",
        "32",
        "--entities",
        "4",
        "--paced-cycles",
        "8",
        "--paced-interval-us",
        "5000",
        "--burst-cycles",
        "16",
        "--burst-interval-us",
        "10",
        "--max-backlog",
        "2",
        "--repeats",
        "1",
        "--base",
        base.to_str().unwrap(),
        "--cleanup",
    ];
    let output = run_study(&args);
    assert!(
        output.status.success(),
        "study failed: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let report = json(&output);
    assert_eq!(report["ok"], true, "{report}");
    let cells = report["repeats"][0]["cells"].as_array().unwrap();
    let refused: u64 = cells
        .iter()
        .map(|cell| {
            cell["value"]["counters"]["total"]["refused_overflow"]
                .as_u64()
                .unwrap()
        })
        .sum();
    let abandoned: u64 = cells
        .iter()
        .map(|cell| {
            cell["value"]["counters"]["total"]["abandoned_cap"]
                .as_u64()
                .unwrap()
        })
        .sum();
    assert!(
        refused > 0,
        "burst must exercise overflow refusals: {report}"
    );
    assert_eq!(abandoned, 0, "no cell should hit its wall cap: {report}");
    for cell in cells {
        assert_eq!(cell["value"]["goals_met"], true, "{cell}");
        assert_eq!(cell["value"]["bounded"], true, "{cell}");
    }
}

#[test]
fn unknown_option_is_a_usage_error_before_any_scratch() {
    let temp = scratch();
    let output = run_study(&[
        "--base",
        temp.path().to_str().unwrap(),
        "--definitely-unknown",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn help_documents_the_limits_and_exact_command() {
    let output = run_study(&["--help"]);
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("--initial-mib 8"));
    assert!(text.contains("--bin qoredb-mixed-study"));
    assert!(text.contains("claim \"none\""));
    assert!(text.contains("virtual FCFS"));
}
