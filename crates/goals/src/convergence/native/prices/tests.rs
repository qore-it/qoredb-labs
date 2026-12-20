use super::clock::{self, Form};
use super::input::{self, GridPoint, Row};
use super::*;
use serde_json::{Value, json};

fn observation(scenario: &str, mask: u64, reason: &str) -> Value {
    json!({
        "scenario": scenario,
        "mask": mask,
        "reason": reason,
        "space": 1,
        "available": 10,
        "space_fits": true,
        "memory": 1,
        "memory_limit": 10,
        "memory_fits": true,
        "queue_ms": 0,
        "urgent": 0,
        "week": 0,
        "month": 0,
    })
}

fn cold_fixture() -> Value {
    let passed: Vec<Value> = D070_CALENDARS
        .iter()
        .map(|name| observation(name, 0, "none"))
        .collect();
    let mut failed = passed.clone();
    failed[0] = observation(D070_CALENDARS[0], 2, "pool_bytes");
    let witness = json!({
        "kind": "preceding_failure",
        "pct": 296,
        "fits": false,
        "scenario": D070_CALENDARS[0],
        "scenario_index": 0,
        "mask": 2,
        "reason": "pool_bytes",
        "failed_scenarios": [D070_CALENDARS[0]],
        "observations": failed,
    });
    let allocations = [(2u64, 11u64), (3, 8), (6, 4)];
    let links: Vec<Value> = [(50u64, "one-cycle", 6u64), (100, "two-fixed", 7)]
        .into_iter()
        .map(|(g, route, service)| {
            let points: Vec<Value> = allocations
                .iter()
                .map(|&(owners, lanes)| {
                    json!({
                        "owners": owners,
                        "lanes": lanes,
                        "first_pct": 297,
                        "fits": true,
                        "first_fit": {"pct": 297, "fits": true, "observations": passed},
                        "witness": witness,
                    })
                })
                .collect();
            json!({
                "g": g,
                "route": route,
                "service": service,
                "fits": true,
                "points": points,
            })
        })
        .collect();
    let frontier = json!({
        "schema": "qoredb-goals/upstream-lifecycle/v1",
        "projection": D070_PROJECTION,
        "projection_kind": "frontier",
        "per": D070_PER,
        "hot": D070_HOT,
        "stock": D070_STOCK,
        "space": D070_SPACE,
        "audit": D070_AUDIT,
        "repair": D070_REPAIR,
        "order": D070_ORDER,
        "search": D070_SEARCH,
        "fits": true,
        "links": links,
        "no_retirement": {
            "bytes_per_decision": 196_608,
            "useful_bytes": 9_440,
            "ratio_floor": 20,
            "ratio_ceil": 21,
            "ratio_ppm": 20_827_119,
            "limit_multiple": 16,
            "limit_bytes_per_decision": 151_040,
            "within_16x_limit": false,
        },
    });
    json!({
        "schema": "qoredb-goals/lifecycle-space/v1",
        "cold": [
            {"projection": 196_608, "projection_kind": "full"},
            frontier,
        ],
    })
}

fn layout_fixture() -> Value {
    let mut rows = Vec::with_capacity(896);
    for g in [50u64, 100] {
        for pending in [false, true] {
            for late in [false, true] {
                for path in ["index", "view"] {
                    for arm in ["base", "grant", "slices", "both"] {
                        for index in 0..14u64 {
                            if arm == "base" && path == "view" {
                                rows.push(json!({
                                    "arm": arm,
                                    "path": path,
                                    "g": g,
                                    "pending": pending,
                                    "late": late,
                                    "label": format!("R{index}"),
                                    "budget": 20_000_000u64,
                                    "count": if index == 13 { 1 } else { 4 },
                                    "checks": 2u64,
                                    "turns": 5u64,
                                    "caller": 100u64,
                                    "local": 10_000u64,
                                    "work": 1_200u64,
                                    "online": 2_400u64,
                                    "extra": 800u64,
                                    "auth_ns": 0u64,
                                    "wire_ns": 100u64,
                                }));
                            } else {
                                rows.push(json!({
                                    "arm": arm,
                                    "path": path,
                                    "g": g,
                                    "pending": pending,
                                    "late": late,
                                    "label": format!("X{index}"),
                                }));
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(rows.len(), 896);
    let mut cells = Vec::with_capacity(9216);
    for arm in ["base", "grant", "slices", "both"] {
        for path in ["index", "view"] {
            for g in [50u64, 100] {
                for pending in [false, true] {
                    for late in [false, true] {
                        for check_ns in CHECK_NS {
                            for write_ns in WRITE_NS {
                                for bytes_ns in BYTES_NS {
                                    for flight_ns in FLIGHT_NS {
                                        cells.push(json!({
                                            "arm": arm,
                                            "path": path,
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
        }
    }
    assert_eq!(cells.len(), 9216);
    json!({
        "schema": "qoredb-goals/layout-space/v1",
        "rows": rows,
        "cells": cells,
    })
}

#[test]
fn synthetic_report_has_groups_boundaries_and_matrix_cardinalities() {
    let layout = layout_fixture();
    let lifecycle = cold_fixture();
    assert!(
        sweep(&layout, &lifecycle).is_err(),
        "pins must reject synthetic bytes"
    );
    let out = sweep_inner(&layout, &lifecycle).unwrap();
    assert_eq!(out["schema"], "qoredb-goals/native-prices/v1");
    let groups = out["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 60);
    for group in groups {
        assert_eq!(group["paired"], 144);
        assert_eq!(group["grid_points"], 144);
        assert_eq!(group["price_cells"], 288);
        assert_eq!(group["best_local_ns"].as_array().unwrap().len(), 3);
        assert_eq!(group["joint"].as_array().unwrap().len(), 3);
        assert_eq!(group["equal_price_counts"].as_array().unwrap().len(), 3);
    }
    assert_eq!(groups[0]["form"], "native");
    assert_eq!(groups[0]["cap"], 0);
    assert_eq!(groups[0]["cadence"], 1);
    assert_eq!(groups[48]["form"], "private");
    assert_eq!(groups[48]["cap"], 0);
    assert_eq!(groups[48]["private_root_lower_bound"], true);
    let boundaries = &out["boundaries"];
    assert_eq!(boundaries["paired_prices"], 8_640);
    assert_eq!(boundaries["priced_losses"], 17_280);
    assert_eq!(boundaries["vote_thresholds"], 51_840);
    assert_eq!(boundaries["menu_checks"], 207_360);
    assert_eq!(boundaries["equal_checks"], 51_840);
    assert_eq!(boundaries["zero_checked"], 51_840);
    assert_eq!(boundaries["all_passed"], true);
    assert_eq!(boundaries["by_form"][0]["form"], "native");
    assert_eq!(boundaries["by_form"][1]["form"], "private");
    assert!(out["admitted"].is_boolean());
    assert_eq!(out["matrix"]["groups"], 60);
    assert_eq!(out["matrix"]["native_groups"], 48);
    assert_eq!(out["matrix"]["private_groups"], 12);
    assert_eq!(out["cold"]["projection"], 81_920);
    assert_eq!(out["cold"]["links"].as_array().unwrap().len(), 2);
    assert_eq!(out["cold"]["hot_retirement_claimed"], false);
    assert_eq!(out["warm"]["fits_inherited_voter_bound"], true);
    assert!(serde_json::to_vec(&out).unwrap().len() < 1 << 20);
}

#[test]
fn corrupt_cardinality_and_grid_points_are_rejected() {
    let lifecycle = cold_fixture();
    let base = layout_fixture();

    let mut bad = base.clone();
    bad["rows"].as_array_mut().unwrap().pop();
    assert!(sweep_inner(&bad, &lifecycle).is_err());
    let mut bad = base.clone();
    bad["cells"].as_array_mut().unwrap().pop();
    assert!(sweep_inner(&bad, &lifecycle).is_err());
    let mut bad = base.clone();
    bad["schema"] = json!("qoredb-goals/layout-space/v0");
    assert!(sweep_inner(&bad, &lifecycle).is_err());

    let mut bad = base.clone();
    let cells = bad["cells"].as_array_mut().unwrap();
    let index = cells
        .iter()
        .position(|cell| {
            cell["arm"] == "base"
                && cell["path"] == "view"
                && cell["g"] == 50
                && cell["pending"] == false
                && cell["late"] == false
                && cell["check_ns"] == 500
                && cell["write_ns"] == 500
                && cell["bytes_ns"] == 4
                && cell["flight_ns"] == 500
        })
        .unwrap();
    cells[index]["check_ns"] = json!(1000);
    assert!(sweep_inner(&bad, &lifecycle).is_err());

    let mut bad = base.clone();
    let rows = bad["rows"].as_array_mut().unwrap();
    let row = rows
        .iter_mut()
        .find(|row| row["arm"] == "base" && row["path"] == "view")
        .unwrap();
    row["turns"] = json!(99);
    assert!(sweep_inner(&bad, &lifecycle).is_err());
}

#[test]
fn corrupt_cold_calendar_rates_and_allocations_are_rejected() {
    let layout = layout_fixture();
    let base = cold_fixture();
    assert!(sweep_inner(&layout, &base).is_ok());
    for mutate in [
        |v: &mut Value| v["cold"][1]["projection"] = json!(D070_PROJECTION - 1),
        |v: &mut Value| v["cold"][1]["per"] = json!(D070_PER - 1),
        |v: &mut Value| v["cold"][1]["hot"] = json!(D070_HOT - 1),
        |v: &mut Value| v["cold"][1]["audit"] = json!(D070_AUDIT - 1),
        |v: &mut Value| v["cold"][1]["repair"] = json!(D070_REPAIR - 1),
        |v: &mut Value| v["cold"][1]["search"] = json!(D070_SEARCH - 1),
        |v: &mut Value| v["cold"][1]["links"][0]["fits"] = json!(false),
        |v: &mut Value| v["cold"][1]["links"][1]["route"] = json!("wrong-route"),
        |v: &mut Value| v["cold"][1]["links"][0]["points"][0]["first_pct"] = json!(296),
        |v: &mut Value| v["cold"][1]["links"][0]["points"][0]["witness"]["pct"] = json!(297),
        |v: &mut Value| {
            v["cold"][1]["links"][0]["points"][0]["first_fit"]["observations"]
                .as_array_mut()
                .unwrap()
                .pop();
        },
        |v: &mut Value| v["cold"][1]["no_retirement"]["within_16x_limit"] = json!(true),
    ] {
        let mut lifecycle = base.clone();
        mutate(&mut lifecycle);
        assert!(sweep_inner(&layout, &lifecycle).is_err());
    }
}

#[test]
fn seals_include_the_final_partial_block_and_single_windows() {
    assert_eq!(clock::seals(1, 1).unwrap(), 1);
    assert_eq!(clock::seals(1, 3).unwrap(), 1);
    assert_eq!(clock::seals(3, 3).unwrap(), 1);
    assert_eq!(clock::seals(4, 3).unwrap(), 2);
    assert_eq!(clock::seals(10_594, 3).unwrap(), 3_532);
    assert_eq!(clock::seals(12_563, 3).unwrap(), 4_188);
    assert_eq!(clock::seals(10_594, 8).unwrap(), 1_325);
    assert_eq!(clock::seals(12_563, 8).unwrap(), 1_571);
    assert_eq!(clock::seals(12_563, 1).unwrap(), 12_563);
    assert!(clock::seals(0, 3).is_err());
    assert!(clock::seals(1, 0).is_err());
}

fn small_row() -> Row {
    Row {
        label: "R".into(),
        g: 50,
        pending: false,
        late: false,
        budget: 1_000_000,
        count: 1,
        checks: 2,
        turns: 5,
        caller: 100,
        local: 10_000,
        work: 1_200,
        online: 2_400,
        extra: 800,
        auth_ns: 0,
        wire_ns: 100,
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

#[test]
fn arithmetic_rounding_and_threshold_neighbours_hold() {
    let cold = input::parse_cold(&cold_fixture()).unwrap();
    assert_eq!(EXTRA_BYTE_BASE, 159_744);
    assert_eq!(WARM_MAX, 28_672);
    assert_eq!(clock::extra_work_ns(0, 32).unwrap(), 4_992);
    assert_eq!(clock::extra_work_ns(1024, 16).unwrap(), 10_112);
    assert_eq!(clock::extra_work_ns(1536, 8).unwrap(), 20_352);
    assert_eq!(clock::extra_work_ns(2048, 32).unwrap(), 5_120);
    assert_eq!(clock::extra_work_ns(0, 4).unwrap(), 39_936);
    assert!(clock::extra_work_ns(0, 0).is_err());
    assert_eq!(clock::support_ns(&cold, 32).unwrap(), 135_659_550);
    assert!(clock::support_ns(&cold, 0).is_err());

    let p = point();
    let row = small_row();
    let vote = VOTE_NS[2];
    let (time_zero, _, _, _) = clock::row_base(&row, &p, &cold, Form::Native, 0, 3, vote).unwrap();
    let mut tight = row.clone();
    tight.budget = u64::try_from(time_zero).unwrap();
    let rows = vec![tight.clone(); 14];
    let quote = clock::Quote {
        point: &p,
        cold: &cold,
        form: Form::Native,
        cap: 0,
        cadence: 3,
        vote,
        cold_fit: true,
    };
    let limit = clock::evaluate_limit(&rows, &quote).unwrap();
    assert_eq!(limit.max_local_ns, Some(0));
    assert_eq!(limit.fits, [false; 4]);
    assert!(!limit.equal_fit);

    let mut below = tight;
    below.budget -= 1;
    let rows = vec![below; 14];
    let limit = clock::evaluate_limit(&rows, &quote).unwrap();
    assert_eq!(limit.max_local_ns, None);
    assert_eq!(limit.fits, [false; 4]);

    let mut generous = row;
    generous.budget = 5_000_000;
    let rows = vec![generous; 14];
    let native_quote = clock::Quote {
        vote: 16_000,
        ..quote
    };
    let native = clock::evaluate_limit(&rows, &native_quote).unwrap();
    let private_quote = clock::Quote {
        form: Form::Private,
        ..native_quote
    };
    let private = clock::evaluate_limit(&rows, &private_quote).unwrap();
    let native_last = native.max_local_ns.expect("native boundary");
    let private_last = private.max_local_ns.expect("private boundary");
    assert!(private_last < native_last);
    assert!(native_last >= 16_000);
}
