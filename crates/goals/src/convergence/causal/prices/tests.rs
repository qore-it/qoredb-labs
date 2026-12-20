use super::clock::{self, Arm, Quote};
use super::cold::{Cold, ColdLink};
use super::input::{self, GridPoint, Row};
use super::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn frontier_cold() -> Cold {
    let mut link_fits = BTreeMap::new();
    link_fits.insert(50, true);
    link_fits.insert(100, true);
    Cold {
        projection: D070_PROJECTION,
        per: D070_PER,
        hot: D070_HOT,
        stock: D070_STOCK,
        space: D070_SPACE,
        audit: D070_AUDIT,
        repair: D070_REPAIR,
        order: D070_ORDER_BPS,
        search: D070_SEARCH,
        links: vec![
            ColdLink {
                g: 50,
                route: "one-cycle".into(),
                service: 6,
                fits: true,
                allocations: vec![[2, 11], [3, 8], [6, 4]],
                first_pct: Some(297),
                failure_pct: 296,
                failed_scenarios: vec![],
            },
            ColdLink {
                g: 100,
                route: "two-fixed".into(),
                service: 7,
                fits: true,
                allocations: vec![[2, 11], [3, 8], [6, 4]],
                first_pct: Some(297),
                failure_pct: 296,
                failed_scenarios: vec![],
            },
        ],
        link_fits,
        no_retirement: json!({}),
        report: json!({"schema": "fixture"}),
    }
}

fn point() -> GridPoint {
    GridPoint {
        check_ns: 500,
        write_ns: 500,
        bytes_ns: 32,
        flight_ns: 500,
    }
}

fn steady_late_row() -> Row {
    Row {
        label: "steady:0:1000".into(),
        g: 100,
        pending: false,
        late: true,
        budget: 800_000_000,
        count: 12_563,
        checks: 2,
        turns: 5,
        caller: 0,
        local: 143_218_200,
        wire_ns: 3_656,
        work: 225_280,
        online: 189_664,
        extra: 40_960,
        h: 16_384,
    }
}

fn small_stream_row(budget: u64) -> Row {
    Row {
        label: "R".into(),
        g: 100,
        pending: false,
        late: false,
        budget,
        count: 1,
        checks: 2,
        turns: 5,
        caller: 0,
        local: 0,
        wire_ns: 0,
        work: 33,
        online: 65_569,
        extra: 40_960,
        h: 16_384,
    }
}

fn layout_fixture() -> Value {
    let mut rows = Vec::with_capacity(112);
    for g in [50u64, 100] {
        for pending in [false, true] {
            for late in [false, true] {
                for index in 0..14u64 {
                    rows.push(json!({
                        "arm": "base",
                        "path": "index",
                        "g": g,
                        "pending": pending,
                        "late": late,
                        "label": format!("R{index}"),
                        "budget": 800_000_000u64,
                        "count": 12_563u64,
                        "checks": 2u64,
                        "turns": 5u64,
                        "caller": 0u64,
                        "local": 1_000u64,
                        "wire_ns": 1_000u64,
                        "work": 184_320u64,
                        "online": 189_664u64,
                        "extra": 40_960u64,
                        "auth_ns": 0u64,
                    }));
                }
            }
        }
    }
    assert_eq!(rows.len(), 112);
    let mut cells = Vec::with_capacity(1_152);
    for g in [50u64, 100] {
        for pending in [false, true] {
            for late in [false, true] {
                for check_ns in CHECK_NS {
                    for write_ns in WRITE_NS {
                        for bytes_ns in BYTES_NS {
                            for flight_ns in FLIGHT_NS {
                                cells.push(json!({
                                    "arm": "base",
                                    "path": "index",
                                    "g": g,
                                    "pending": pending,
                                    "late": late,
                                    "check_ns": check_ns,
                                    "write_ns": write_ns,
                                    "bytes_ns": bytes_ns,
                                    "flight_ns": flight_ns,
                                }));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cells.len(), 1_152);
    json!({
        "schema": "qoredb-goals/layout-space/v1",
        "rows": rows,
        "cells": cells,
    })
}

#[test]
fn inherited_bytes_rotation_and_byte_ceilings_round_once() {
    check_voter_bytes().unwrap();
    assert_eq!(TRANSFER_BYTES, 31_232);
    assert_eq!(ORDER_EXTRA_BPS, 392_367_616);
    assert_eq!(D070_ORDER + ORDER_EXTRA_BPS, 1_083_273_391);
    assert_eq!(2 * EXTENT_BYTES, 61_440);
    assert_eq!(PASS_BYTES, 163_840);
    assert_eq!(COMBINED_EXTRA_BYTES, 225_280);
    assert_eq!(clock::combined_extra_ns(32).unwrap(), 7_040);
    assert_eq!(clock::combined_extra_ns(16).unwrap(), 14_080);
    assert_eq!(clock::combined_extra_ns(8).unwrap(), 28_160);
    assert_eq!(clock::combined_extra_ns(4).unwrap(), 56_320);
    assert_eq!(clock::rotation_ns(100).unwrap(), 2_499);
    assert_eq!(clock::rotation_ns(50).unwrap(), 4_998);
    assert!(clock::combined_extra_ns(0).is_err());
    assert!(clock::rotation_ns(64).is_err());
    assert_eq!(clock::seals(1, 3).unwrap(), 1);
    assert_eq!(clock::seals(3, 3).unwrap(), 1);
    assert_eq!(clock::seals(4, 3).unwrap(), 2);
    assert_eq!(clock::seals(12_563, 3).unwrap(), 4_188);

    let cold = frontier_cold();
    assert_eq!(clock::support_ns(&cold, 32).unwrap(), 135_659_550);
    assert_eq!(clock::support_cpu(&cold, 32, 1_000_000).unwrap(), 169_575);
    let p = point();
    let row = small_stream_row(10_000_000);
    let (time0, cpu0, slope, cpu_slope) =
        clock::coefficients(&row, &p, &cold, Arm::Stream, 16_000).unwrap();
    assert_eq!((time0, cpu0, slope, cpu_slope), (36_043, 1_717_789, 2, 4));
    assert_eq!(input::padded_h(40_960).unwrap(), 16_384);
    assert_eq!(input::padded_h(49_152).unwrap(), 20_480);
    assert!(input::padded_h(40_962).is_err());
    assert!(input::padded_h(40_000).is_err());
}

#[test]
fn representative_stream_boundary_and_menu_fits() {
    let cold = frontier_cold();
    let p = point();
    let row = steady_late_row();
    let rows = vec![row; 14];
    let quote = Quote {
        point: &p,
        cold: &cold,
        arm: Arm::Stream,
        vote: 16_000,
        cold_fit: true,
    };
    let limit = clock::evaluate_limit(&rows, &quote).unwrap();
    assert_eq!(limit.max_local_ns, Some(1_248));
    assert_eq!(limit.next_ns, 1_249);
    assert_eq!(limit.binding, "steady:0:1000");
    assert!(!limit.cpu_binding);
    assert_eq!(limit.fits, [true, false, false, false]);
    assert!(!limit.equal_fit);

    let early = steady_late_row();
    let mut early = early;
    early.late = false;
    early.work = 184_320;
    let early_limit = clock::evaluate_limit(&vec![early; 14], &quote).unwrap();
    assert_eq!(early_limit.max_local_ns, Some(2_208));
    assert_eq!(early_limit.next_ns, 2_209);
}

#[test]
fn elapsed_and_cpu_failure_modes_reject_zero() {
    let cold = frontier_cold();
    let p = point();
    let base = small_stream_row(10_000_000);
    let (time0, _, slope, _) = clock::coefficients(&base, &p, &cold, Arm::Stream, 16_000).unwrap();
    let mut tight = base.clone();
    tight.budget = u64::try_from(time0 - 1).unwrap();
    let quote = Quote {
        point: &p,
        cold: &cold,
        arm: Arm::Stream,
        vote: 16_000,
        cold_fit: true,
    };
    let limit = clock::evaluate_limit(&vec![tight; 14], &quote).unwrap();
    assert_eq!(limit.max_local_ns, None);
    assert_eq!(limit.next_ns, 0);
    assert!(!limit.cpu_binding);
    assert_eq!(limit.fits, [false; 4]);
    assert!(!limit.equal_fit);
    assert!(time0 + slope > 0);

    let mut cpu_cold = frontier_cold();
    cpu_cold.hot = 1_000_000_000_000_000;
    cpu_cold.audit = 0;
    cpu_cold.repair = 0;
    cpu_cold.search = 0;
    let quote = Quote {
        point: &p,
        cold: &cpu_cold,
        arm: Arm::Stream,
        vote: 16_000,
        cold_fit: true,
    };
    let cpu_fail = clock::evaluate_limit(&vec![base.clone(); 14], &quote).unwrap();
    assert_eq!(cpu_fail.max_local_ns, None);
    assert_eq!(cpu_fail.next_ns, 0);
    assert!(cpu_fail.cpu_binding);
    assert_eq!(cpu_fail.fits, [false; 4]);
}

#[test]
fn layout_pins_preserve_base_index_rows_and_grid() {
    let layout = layout_fixture();
    let data = input::parse_layout(&layout).unwrap();
    assert_eq!(data.cases.len(), 4);
    for case in data.cases.values() {
        assert_eq!(case.early.len(), 14);
        assert_eq!(case.late.len(), 14);
        assert_eq!(case.points.len(), 144);
    }
    let mut bad = layout.clone();
    bad["rows"].as_array_mut().unwrap().pop();
    assert!(input::parse_layout(&bad).is_err());
    let mut bad = layout.clone();
    bad["cells"].as_array_mut().unwrap().pop();
    assert!(input::parse_layout(&bad).is_err());
    let mut bad = layout.clone();
    bad["cells"][0]["check_ns"] = json!(600);
    assert!(input::parse_layout(&bad).is_err());
    let mut bad = layout.clone();
    bad["rows"][0]["extra"] = json!(40_961);
    assert!(input::parse_layout(&bad).is_err());
    let mut bad = layout.clone();
    bad["rows"][0]["turns"] = json!(99);
    assert!(input::parse_layout(&bad).is_err());
    assert!(sweep(&layout, b"{}").is_err());
}

#[test]
fn summary_has_sixteen_groups_and_counts_every_boundary() {
    let data = input::parse_layout(&layout_fixture()).unwrap();
    let cold = frontier_cold();
    let out = summary::build(&data, &cold).unwrap();
    assert_eq!(out["schema"], SCHEMA);
    let groups = out["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 16);
    for group in groups {
        assert_eq!(group["paired"], 144);
        assert_eq!(group["grid_points"], 144);
        assert_eq!(group["price_cells"], 288);
        assert_eq!(group["best_local_ns"].as_array().unwrap().len(), 3);
        assert_eq!(group["joint"].as_array().unwrap().len(), 3);
        assert_eq!(group["equal_price_counts"].as_array().unwrap().len(), 3);
        for row in group["joint"].as_array().unwrap() {
            assert_eq!(row.as_array().unwrap().len(), 4);
        }
        assert!(group["cold_fit"].is_boolean());
        assert!(group["optimistic_lower_bound"].is_boolean());
    }
    let boundaries = &out["boundaries"];
    assert_eq!(boundaries["paired_prices"], 2_304);
    assert_eq!(boundaries["priced_losses"], 4_608);
    assert_eq!(boundaries["vote_thresholds"], 13_824);
    assert_eq!(boundaries["menu_checks"], 55_296);
    assert_eq!(boundaries["equal_checks"], 13_824);
    assert_eq!(boundaries["zero_checked"], 13_824);
    assert_eq!(boundaries["all_passed"], true);
    assert_eq!(
        boundaries["cpu_bound_checked"].as_u64().unwrap()
            + boundaries["elapsed_bound_checked"].as_u64().unwrap(),
        13_824
    );
    assert_eq!(boundaries["by_arm"].as_array().unwrap().len(), 4);
    assert_eq!(boundaries["by_arm"][0]["arm"], "complete");
    assert_eq!(boundaries["by_arm"][3]["arm"], "stream");
    assert!(out["admitted"].is_boolean());
    assert_eq!(out["matrix"]["groups"], 16);
    assert_eq!(out["matrix"]["two_extent_bytes"], 61_440);
    assert_eq!(out["matrix"]["inherited_hot_cap"], 65_536);
    assert_eq!(out["cold"]["order"], 1_083_273_391);
    assert_eq!(out["cold"]["projection"], 81_920);
    assert!(serde_json::to_vec(&out).unwrap().len() < 512 << 10);
}
