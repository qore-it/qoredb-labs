use super::super::cells::{self as layout_cells, build_cell, sweep};
use super::super::{ARMS, rows, summary};
use super::{base_row, case, cold_all, point};
use serde_json::json;

#[test]
fn cell_boundaries_round_three_byte_terms_separately() {
    let r = base_row("base", 50, false, "index", false, "R");
    let rows = [&r; 14];
    let c = build_cell(case("base"), &rows, point(), true).unwrap();
    assert_eq!(c.max_step_ns, Some(32_000));
    assert_eq!(c.next_ns, 32_001);
    assert_eq!(c.one, [true, true, false]);
    assert_eq!(c.two, [true, false, false]);
    let mut r16 = r.clone();
    r16.budget = 16_000;
    let c16 = build_cell(case("base"), &[&r16; 14], point(), true).unwrap();
    assert_eq!(c16.max_step_ns, Some(16_000));
    assert_eq!(c16.next_ns, 16_001);
    assert_eq!(c16.one, [true, false, false]);
    assert_eq!(c16.two, [false, false, false]);
    let mut rounded = base_row("base", 50, false, "index", false, "R");
    rounded.budget = 2;
    rounded.work = 1;
    rounded.online = 1;
    assert_eq!(layout_cells::used(&rounded, 0, 0, 8, 0, 0), 2);
    assert_eq!(layout_cells::cpu(&rounded, 0, 0, 8), 2);
    let cround = build_cell(case("base"), &[&rounded; 14], point(), true).unwrap();
    assert_eq!((cround.max_step_ns, cround.next_ns), (Some(0), 1));
    let mut over = rounded.clone();
    over.extra = 1;
    assert_eq!(layout_cells::used(&over, 0, 0, 8, 0, 0), 3);
    let cover = build_cell(case("base"), &[&over; 14], point(), true).unwrap();
    assert_eq!((cover.max_step_ns, cover.next_ns), (None, 0));
    let mut mixed = base_row("base", 50, false, "index", false, "R");
    mixed.budget = 1000;
    mixed.count = 1;
    mixed.checks = 2;
    mixed.turns = 5;
    mixed.caller = 20;
    mixed.local = 10;
    mixed.wire_ns = 30;
    mixed.work = 1;
    mixed.online = 1;
    mixed.extra = 3;
    mixed.auth_ns = 5;
    assert_eq!(layout_cells::used(&mixed, 1, 2, 8, 0, 0), 76);
    assert_eq!(layout_cells::cpu(&mixed, 1, 2, 8), 70);
    let cf = build_cell(case("base"), &[&r; 14], point(), false).unwrap();
    assert_eq!(cf.max_step_ns, Some(32_000));
    assert_eq!(cf.one, [false; 3]);
    assert_eq!(cf.two, [false; 3]);
    assert!(build_cell(case("base"), &[&r; 13], point(), true).is_err());
    let mut bad = r.clone();
    bad.turns = 0;
    bad.checks = 1;
    assert!(build_cell(case("base"), &[&bad; 14], point(), true).is_err());
    let mut zero = r.clone();
    zero.local = 101;
    zero.budget = 100;
    let c0 = build_cell(case("base"), &[&zero; 14], point(), true).unwrap();
    assert_eq!((c0.max_step_ns, c0.next_ns), (None, 0));
    assert_eq!(c0.one, [false; 3]);
    assert_eq!(c0.two, [false; 3]);
}

#[test]
fn cold_control_requires_seven_clean_scenarios() {
    let audit = json!({
        "fits": true,
        "observations": (0..7).map(|_| json!({"resource":0,"memory_fits":true})).collect::<Vec<_>>()
    });
    let report = json!({
        "schema": "qoredb-goals/upstream-owner-reprice/v1",
        "prices": [
            {"route":"one-cycle","priority":"foreground","service":6,"shared_gbps":50,
             "points":[{"audit":audit}]},
            {"route":"two-fixed","priority":"foreground","service":7,"shared_gbps":100,
             "points":[{"audit":{"fits":false,"observations":(0..7).map(|_| json!({"resource":32,"memory_fits":false})).collect::<Vec<_>>()}}]}
        ]
    });
    assert!(layout_cells::cold_fit(&report, 50).unwrap());
    assert!(!layout_cells::cold_fit(&report, 100).unwrap());
    assert!(layout_cells::cold_fit(&report, 75).is_err());
    let mut good = report;
    good["prices"][1]["points"][0]["audit"]["fits"] = json!(true);
    good["prices"][1]["points"][0]["audit"]["observations"] = json!(
        (0..7)
            .map(|_| json!({"resource":0,"memory_fits":true}))
            .collect::<Vec<_>>()
    );
    assert!(layout_cells::cold_fit(&good, 100).unwrap());
    good["prices"][0]["points"][0]["audit"]["observations"] = json!([]);
    assert!(layout_cells::cold_fit(&good, 50).is_err());
    assert!(layout_cells::cold_fit(&good, 100).unwrap());
}

fn all_rows() -> Vec<rows::Row> {
    let mut rows = Vec::with_capacity(896);
    for g in [50u64, 100] {
        for pending in [false, true] {
            for late in [false, true] {
                for path in ["index", "view"] {
                    for arm in ARMS {
                        for i in 0..14 {
                            rows.push(base_row(arm, g, pending, path, late, &format!("R{i}")));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(rows.len(), 896);
    rows
}

#[test]
fn sweep_is_complete_and_reports_joint_counts_and_maxima() {
    let rows = all_rows();
    let (cells, summary) = sweep(&rows, cold_all()).unwrap();
    assert_eq!(cells.len(), 9216);
    assert_eq!(summary["rows"], 896);
    assert_eq!(summary["groups"], 64);
    assert_eq!(summary["cells"], 9216);
    assert_eq!(cells[0].max_step_ns, Some(32_000));
    assert_eq!(cells[0].next_ns, 32_001);
    let groups = summary["joint"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 64);
    let find = |arm: &str, path: &str, link: u64, pending: bool, force: u64| {
        groups
            .iter()
            .find(|group| {
                group["arm"] == arm
                    && group["path"] == path
                    && group["link"] == link
                    && group["pending"] == pending
                    && group["force"] == force
            })
            .unwrap()
    };
    let base = find("base", "index", 50, false, 1);
    assert_eq!(base["counts"]["16000"], 144);
    assert_eq!(base["counts"]["32000"], 144);
    assert_eq!(base["counts"]["646641"], 0);
    assert_eq!(base["max_step_ns"], 32_000);
    assert_eq!(base["added_vs_base"]["16000"], 0);
    assert_eq!(base["lost_vs_base"]["16000"], 0);
    let two = find("both", "view", 100, true, 2);
    assert_eq!(two["counts"]["16000"], 144);
    assert_eq!(two["counts"]["32000"], 0);
    assert_eq!(two["max_step_ns"], 16_000);
    assert_eq!(
        summary["joint"]["by_step"][0]["arms"]["base"]["50"]["serial"]["one"]["both"],
        144
    );
    let c = &summary["joint"]["by_step"][0]["arms"]["base"]["50"]["serial"]["one"];
    let sum = c["both"].as_u64().unwrap()
        + c["view_only"].as_u64().unwrap()
        + c["index_only"].as_u64().unwrap()
        + c["neither"].as_u64().unwrap();
    assert_eq!(sum, 144);
    let bad = vec![cells[0].clone(), cells[0].clone()];
    assert!(summary::build(&[], &bad, &cold_all()).is_err());
    let mut swapped = cold_all();
    swapped.swap(0, 1);
    assert!(sweep(&rows, swapped).is_err());
}
