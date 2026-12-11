use super::summary::summarize;
use super::*;

fn cell(name: &str, eligible: bool, correctness: bool, throughput: Option<f64>) -> CellRun {
    CellRun {
        value: json!({"name": name, "error": if eligible { Value::Null } else { json!("boom") }}),
        eligible,
        correctness_ok: correctness,
        goals_met: eligible,
        bounded: eligible,
        throughput,
        p99_completion_ns: Some(100),
        refusals: 0,
    }
}

#[test]
fn balanced_order_rotates_every_repeat() {
    let expected = [
        vec![0, 1, 2, 3],
        vec![1, 2, 3, 0],
        vec![2, 3, 0, 1],
        vec![3, 0, 1, 2],
    ];
    for (repeat, order) in expected.iter().enumerate() {
        assert_eq!(balanced_order(repeat as u32), *order);
    }
}

#[test]
fn ineligible_pair_is_not_ranked_but_is_captured() {
    let scan = cell("scan_maintenance_off", true, true, Some(10.0));
    let quick = cell("allocator_snapshot_maintenance_off", false, false, None);
    let value = comparison(
        "scan_vs_allocator_snapshot_maintenance_off",
        Some(&scan),
        Some(&quick),
    );
    assert_eq!(value["eligible"], false);
    assert!(value["rank"].is_null());
    assert!(
        value["withheld_reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("correctness"))
    );
}

#[test]
fn eligible_pair_ranks_the_higher_throughput() {
    let left = cell("left", true, true, Some(10.0));
    let right = cell("right", true, true, Some(20.0));
    let value = comparison("pair", Some(&left), Some(&right));
    assert_eq!(value["eligible"], true);
    assert_eq!(value["faster"], "right");
    assert_eq!(value["delta"], json!(-10.0));
}

#[test]
fn summary_withholds_a_rank_when_any_repeat_is_ineligible() {
    let options = Options::parse(&["--repeats".into(), "2".into()]).unwrap();
    let mut cells = Vec::new();
    for (name, eligible) in [
        ("scan_maintenance_off", true),
        ("scan_maintenance_off", false),
        ("allocator_snapshot_maintenance_off", true),
        ("allocator_snapshot_maintenance_off", true),
        ("scan_maintenance_on", true),
        ("scan_maintenance_on", true),
        ("allocator_snapshot_maintenance_on", true),
        ("allocator_snapshot_maintenance_on", true),
    ] {
        cells.push(cell(
            name,
            eligible,
            eligible,
            if eligible { Some(5.0) } else { None },
        ));
    }
    let summary = summarize(&cells, &options);
    let rank = &summary["ranks"]["scan_vs_allocator_snapshot_maintenance_off"];
    assert!(rank["winner"].is_null());
    assert!(rank["withheld_reason"].is_string());
}
