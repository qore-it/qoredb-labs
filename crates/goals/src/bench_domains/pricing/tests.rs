use super::arithmetic::{add, mul, rate, scale, sets};
use super::report::Report;
use super::{Input, assess};
use serde_json::{Value, json};

const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Two ranges whose encoded lengths split into 9/16 bytes per group.
fn build(shared: u64, link: u64, mode: &str) -> Value {
    let masks: Vec<u8> = if mode == "balanced" {
        vec![0, 9]
    } else {
        vec![0, 15]
    };
    let wrapper = if mode == "balanced" { 108 } else { 172 };
    let marker = wrapper + 64;
    let route = 268 + wrapper + 64;
    let pieces = [9u64, 16];
    let mut links = vec![vec![0u64; 8]; 8];
    for (&mask, &piece) in masks.iter().zip(&pieces) {
        let slots: Vec<usize> = (0..4)
            .map(|i| 2 * i + usize::from((mask >> i) & 1))
            .collect();
        for &src in &slots {
            for &dst in &slots {
                if src != dst {
                    links[src][dst] += piece;
                }
            }
        }
    }
    let peak = *links.iter().flatten().max().unwrap();
    let cold = 2 * (9 + 16) + 16 * route + 4 * 408;
    let catalog = 408 * 2 + 57 + 2 * route;
    let repair = 4 * 25 + cold + catalog;
    let returning = 2 * 25 + catalog;
    let (read, proof) = (40u64, 816u64);
    let visits = 2 * marker;
    let point = ((read + proof + visits) * 200_000_000u64).div_ceil(1536);
    let (movement, scan) = (10u64, 10u64);
    // history == logical and repair_seconds == 1 collapse rate() to div_ceil.
    let shared_price = movement + scan + point + 30 + repair.max(returning);
    let link_price = peak;
    let arm = json!({
        "schedule": {
            "marker": wrapper,
            "mode": mode,
            "lengths": [18, 31],
            "plan": if mode == "balanced" { Value::Null } else { json!({"masks": masks}) },
            "loads": {"links": links},
        },
        "metadata": {"retained_bytes": marker, "audit_replay_bytes": 60},
        "inventory": {
            "manifest_sha256": HASH, "ranges": 2, "object_bytes": 49,
            "transactions": 2, "allocated_bytes": 128,
        },
        "passes": [
            {"read_bytes": read, "proof_touch_bytes": proof,
             "counters": {"shards": 4, "shard_reads": 4}},
            {"read_bytes": read, "proof_touch_bytes": proof,
             "counters": {"shards": 4, "shard_reads": 4}},
        ],
        "assessment": {"movement_bps": movement, "scan_bps": scan, "point_bps": point},
        "row": {"coded_bytes": 100, "peak_link_bytes": peak,
            "required_link_bps": link_price, "restart_us": 5},
    });
    let mut control = arm.clone();
    control["metadata"]["retained_bytes"] = json!(if mode == "balanced" { 236 } else { 172 });
    json!({
        "schema": "qoredb-goals/bench-extent/v1",
        "status": "passed",
        "sizes": {"schema": "qoredb-goals/placement-sizes/v1", "payload_bytes": [128, 128]},
        "budget": {"values": {
            "schema": "qoredb-goals/pack-budget/v1", "history_bytes": 1536,
            "repair_seconds": 1, "audit_seconds": 2, "shared_bps": shared, "link_bps": link,
            "growth_payload_bps": 1, "scan_payload_bps": 1, "point_payload_bps": 200_000_000,
        }},
        "runs": [arm, control],
        "comparison": {"manifest_sha256": HASH, "logical_bytes": 1536, "extents": {"policies": [
            {"label": "extent", "grouped": true, "turns": 1, "cost": {
                "catalog_bytes_per_sweep": catalog, "cold_open_bytes": cold,
                "logical_bytes": 1536, "history_bytes": 1536, "link_bps": link_price,
                "repair_sample_bytes": repair, "return_sample_bytes": returning,
                "rescheduled_shared_bps": shared_price, "utilization_percent": 80,
                "timer_us_per_repeated_sample": 2000, "timer_only_sets": 1,
                "slowest_repair_busy_us": 2000,
            }},
        ]}},
    })
}

fn control_input() -> Input {
    Input {
        groups: 4,
        group_bytes: 25,
        peak_bytes: 16,
        point_bytes: 40,
        point_reads: 4,
        cold_record_bytes: 816,
        seal_bytes: 64,
        cold_read_bytes: 50,
        repair_record_bytes: 816,
        repair_us: 2000,
        restart_us: 5,
        partial_repair_bytes: 50,
        allocated_bytes: 128,
        map_bytes: 4,
    }
}

fn wide_input(groups: usize) -> Input {
    Input {
        groups,
        group_bytes: if groups == 5 { 17 } else { 13 },
        peak_bytes: if groups == 5 { 13 } else { 11 },
        point_bytes: if groups == 5 { 60 } else { 80 },
        point_reads: if groups == 5 { 6 } else { 8 },
        cold_record_bytes: 816,
        seal_bytes: 64,
        cold_read_bytes: if groups == 5 { 51 } else { 52 },
        repair_record_bytes: 816,
        repair_us: 3000,
        restart_us: 7,
        partial_repair_bytes: 50,
        allocated_bytes: if groups == 5 { 96 } else { 80 },
        map_bytes: 5,
    }
}

#[test]
fn reproduces_the_checked_four_group_control() {
    let result = assess(&build(20_000, 20, "online"), &control_input()).unwrap();
    assert_eq!(result["control"]["shared_bps"], json!(172_928_444));
    assert_eq!(result["control"]["link_bps"], json!(16));
    assert_eq!(result["control"]["cold_open_bytes"], json!(9_746));
    assert_eq!(result["control"]["catalog_bytes_per_sweep"], json!(1_881));
    assert_eq!(result["point"]["reproduces_control"], json!(true));
    assert_eq!(result["media"]["same_media_as_report"], json!(true));
    assert_eq!(result["shared_bps"], json!(172_929_324));
    assert_eq!(result["link_bps"], json!(16));
    assert_eq!(result["geometry"]["stored_bytes"], json!(100));
    assert_eq!(result["geometry"]["return_body_bytes"], json!(50));
    assert_eq!(result["repair"]["sample_bytes"], json!(12_607));
}

#[test]
fn wider_media_charge_every_surviving_slot_and_one_full_readback() {
    let report = build(10_000_000_000, 1_000_000_000, "online");
    let five = assess(&report, &wide_input(5)).unwrap();
    assert_eq!(five["geometry"]["modelled_group_bytes"], json!(17));
    assert_eq!(five["geometry"]["stored_bytes"], json!(85));
    assert_eq!(five["geometry"]["return_body_bytes"], json!(51));
    assert_eq!(five["geometry"]["floor_link_bytes"], json!(11));
    assert_eq!(five["repair"]["sample_bytes"], json!(12_593));
    assert_eq!(five["repair"]["phase_bps"], json!(12_593));
    assert_eq!(five["point"]["bps"], json!(175_520_834));
    assert_eq!(five["shared_bps"], json!(175_533_477));
    assert_eq!(five["link_bps"], json!(13));
    let six = assess(&report, &wide_input(6)).unwrap();
    assert_eq!(six["geometry"]["modelled_group_bytes"], json!(13));
    assert_eq!(six["geometry"]["stored_bytes"], json!(78));
    assert_eq!(six["repair"]["sample_bytes"], json!(12_587));
    assert_eq!(six["point"]["bps"], json!(178_125_000));
    assert_eq!(six["shared_bps"], json!(178_137_637));
    assert_eq!(six["link_bps"], json!(11));
}

#[test]
fn interrupted_restart_charges_the_discarded_work_and_one_more_open() {
    let five = assess(
        &build(10_000_000_000, 1_000_000_000, "online"),
        &wide_input(5),
    )
    .unwrap();
    assert_eq!(five["interrupted"]["sample_bytes"], json!(23_270));
    assert_eq!(five["interrupted"]["extra_bytes"], json!(10_677));
    assert_eq!(five["interrupted"]["open_bytes"], json!(10_627));
    assert_eq!(five["interrupted"]["phase_bps"], json!(23_270));
    assert_eq!(five["interrupted"]["shared_bps"], json!(175_544_154));
    assert_eq!(five["interrupted_shared_bps"], json!(175_544_154));
}

#[test]
fn quarter_link_uses_twenty_five_percent_of_the_usable_direct_budget() {
    let five = assess(&build(10_000_000_000, 65, "online"), &wide_input(5)).unwrap();
    assert_eq!(five["screens"]["quarter_link_bps"], json!(13));
    assert_eq!(five["fits_quarter_link"], json!(true));
    assert_eq!(five["screens"]["floor_exceeds_quarter_link"], json!(false));
    let tight = assess(&build(10_000_000_000, 64, "online"), &wide_input(5)).unwrap();
    assert_eq!(tight["fits_quarter_link"], json!(false));
    let floor_tight = assess(&build(10_000_000_000, 39, "online"), &wide_input(6)).unwrap();
    assert_eq!(floor_tight["fits_quarter_link"], json!(false));
    assert_eq!(
        floor_tight["screens"]["floor_exceeds_quarter_link"],
        json!(true)
    );
}

#[test]
fn the_strong_control_keeps_the_report_price_at_equal_cost() {
    // The prototype pays an extra cold pass, not the established control.
    let report = build(216_161_000, 1_000_000_000, "online");
    let four = assess(&report, &control_input()).unwrap();
    assert_eq!(four["control"]["shared_bps"], json!(172_928_444));
    assert_eq!(four["shared_bps"], json!(172_929_324));
    assert_eq!(four["fits_with_headroom"], json!(false));
    assert_eq!(four["screens"]["control_fits_with_headroom"], json!(true));
    assert_eq!(four["control_fits_at_equal_cost"], json!(true));

    let scaled = assess(&build(200_000_000, 1_000_000_000, "online"), &wide_input(5)).unwrap();
    assert_eq!(scaled["fits_with_headroom"], json!(false));
    assert_eq!(scaled["screens"]["fits_at_equal_cost"], json!(true));
    assert_eq!(
        scaled["screens"]["control_fits_with_headroom"],
        json!(false)
    );
    assert_eq!(scaled["control_fits_at_equal_cost"], json!(true));
    assert_eq!(scaled["screens"]["equal_cost"]["numerator"], json!(5));
}

#[test]
fn folding_groups_onto_four_sites_removes_required_pieces() {
    let report = build(10_000_000_000, 1_000_000_000, "online");
    let four = assess(&report, &control_input()).unwrap();
    assert_eq!(
        four["screens"]["independence_collapse"]["decodable_if_folded"],
        json!(true)
    );
    let five = assess(&report, &wide_input(5)).unwrap();
    assert_eq!(
        five["screens"]["independence_collapse"]["survivors_if_folded_onto_four_sites"],
        json!(2)
    );
    assert_eq!(
        five["screens"]["independence_collapse"]["missing_pieces"],
        json!(1)
    );
    let six = assess(&report, &wide_input(6)).unwrap();
    assert_eq!(
        six["screens"]["independence_collapse"]["decodable_if_folded"],
        json!(false)
    );
    assert_eq!(
        six["screens"]["independence_collapse"]["missing_pieces"],
        json!(2)
    );
}

#[test]
fn anchors_add_shard_reads_but_not_a_second_proof_record() {
    let mut report = build(10_000_000_000, 1_000_000_000, "online");
    let point = ((60 + 816 + 472) * 200_000_000u64).div_ceil(1536);
    for arm in 0..2 {
        for pass in report["runs"][arm]["passes"].as_array_mut().unwrap() {
            pass["extra_frames"] = json!(1);
            pass["read_bytes"] = json!(60);
            pass["counters"]["shard_reads"] = json!(6);
        }
        report["runs"][arm]["assessment"]["point_bps"] = json!(point);
    }
    let shared = 10 + 10 + point + 30 + 11_727;
    report["comparison"]["extents"]["policies"][0]["cost"]["rescheduled_shared_bps"] =
        json!(shared);
    let input = Input {
        point_bytes: 60,
        point_reads: 6,
        ..control_input()
    };
    let result = assess(&report, &input).unwrap();
    assert_eq!(result["point"]["proof_records"], json!(2));
    assert_eq!(result["point"]["proof_bytes"], json!(816));
    assert_eq!(result["point"]["bps"], json!(175_520_834));
    assert_eq!(result["point"]["reproduces_control"], json!(true));
    assert_eq!(result["control"]["shared_bps"], json!(shared));
}

#[test]
fn unknown_or_disagreeing_reports_fail_closed() {
    for (pointer, value) in [
        ("/schema", json!("qoredb-goals/bench-window/v1")),
        ("/status", json!("failed")),
        ("/comparison/manifest_sha256", json!("wrong")),
        ("/sizes/schema", json!("qoredb-goals/placement-sizes/v2")),
        ("/sizes/payload_bytes/0", json!(127)),
        (
            "/budget/values/schema",
            json!("qoredb-goals/pack-budget/v2"),
        ),
        ("/budget/values/audit_seconds", json!(1)),
        ("/comparison/logical_bytes", json!(1)),
        ("/runs/0/inventory/ranges", json!(3)),
        ("/runs/0/inventory/object_bytes", json!(48)),
        ("/runs/0/inventory/transactions", json!(0)),
        ("/runs/0/schedule/mode", json!("digest")),
        ("/runs/0/schedule/marker", json!(108)),
        ("/runs/0/schedule/loads/links/0/2", json!(99)),
        ("/runs/0/metadata/retained_bytes", json!(172)),
        ("/runs/1/inventory/manifest_sha256", json!("other")),
        ("/runs/1/inventory/ranges", json!(3)),
        ("/runs/1/schedule/lengths/0", json!(19)),
        ("/runs/0/passes/1/read_bytes", json!(41)),
        ("/runs/0/passes/0/proof_touch_bytes", json!(815)),
        ("/runs/0/passes/0/counters/shard_reads", json!(3)),
        ("/runs/0/passes/0/counters/shards", json!(5)),
        (
            "/comparison/extents/policies/0/cost/rescheduled_shared_bps",
            json!(1),
        ),
        (
            "/comparison/extents/policies/0/cost/cold_open_bytes",
            json!(1),
        ),
        (
            "/comparison/extents/policies/0/cost/catalog_bytes_per_sweep",
            json!(1),
        ),
        (
            "/comparison/extents/policies/0/cost/repair_sample_bytes",
            json!(1),
        ),
        (
            "/comparison/extents/policies/0/cost/return_sample_bytes",
            json!(1),
        ),
        (
            "/comparison/extents/policies/0/cost/utilization_percent",
            json!(75),
        ),
        (
            "/comparison/extents/policies/0/cost/timer_only_sets",
            json!(2),
        ),
        ("/comparison/extents/policies/0/grouped", json!(false)),
        ("/runs/0/row/peak_link_bytes", json!(15)),
        ("/runs/0/row/coded_bytes", json!(99)),
        ("/runs/0/row/required_link_bps", json!(15)),
    ] {
        let mut report = build(20_000, 20, "online");
        *report.pointer_mut(pointer).unwrap() = value;
        assert!(assess(&report, &control_input()).is_err(), "{pointer}");
    }
    for pointer in [
        "/runs",
        "/runs/0/schedule/lengths",
        "/runs/0/schedule/loads",
        "/runs/0/passes",
        "/comparison/extents/policies",
        "/budget/values",
    ] {
        let mut report = build(20_000, 20, "online");
        *report.pointer_mut(pointer).unwrap() = Value::Null;
        assert!(assess(&report, &control_input()).is_err(), "{pointer}");
    }
    let mut short = build(20_000, 20, "online");
    short["runs"][0]["schedule"]["plan"]["masks"] = json!([0]);
    assert!(assess(&short, &control_input()).is_err());
    let mut wide = build(20_000, 20, "online");
    wide["runs"][0]["schedule"]["plan"]["masks"] = json!([0, 16]);
    assert!(assess(&wide, &control_input()).is_err());
    let mut planned = build(20_000, 20, "balanced");
    planned["runs"][0]["schedule"]["plan"] = json!({"masks": [0, 9]});
    planned["runs"][1]["schedule"]["plan"] = json!({"masks": [0, 9]});
    assert!(assess(&planned, &control_input()).is_err());
    let mut extra = build(20_000, 20, "online");
    let clone = extra["runs"][0].clone();
    extra["runs"].as_array_mut().unwrap().push(clone);
    assert!(assess(&extra, &control_input()).is_err());
}

#[test]
fn impossible_or_unmeasured_media_fail_closed() {
    let report = build(20_000, 20, "online");
    let base = wide_input(5);
    let mutate = |change: fn(&mut Input)| {
        let mut input = base;
        change(&mut input);
        input
    };
    for (label, input) in [
        ("groups high", mutate(|i| i.groups = 7)),
        ("groups low", mutate(|i| i.groups = 3)),
        ("group bytes", mutate(|i| i.group_bytes = 16)),
        ("peak low", mutate(|i| i.peak_bytes = 10)),
        ("peak high", mutate(|i| i.peak_bytes = 18)),
        ("point bytes", mutate(|i| i.point_bytes = 0)),
        ("point reads", mutate(|i| i.point_reads = 2)),
        ("point under read", mutate(|i| i.point_bytes = 5)),
        ("cold record", mutate(|i| i.cold_record_bytes = 0)),
        ("repair time", mutate(|i| i.repair_us = 0)),
        ("restart time", mutate(|i| i.restart_us = 0)),
        ("map", mutate(|i| i.map_bytes = 0)),
        ("footprint", mutate(|i| i.allocated_bytes = 84)),
        ("group overflow", mutate(|i| i.group_bytes = u64::MAX)),
    ] {
        assert!(assess(&report, &input).is_err(), "{label}");
    }
    let read_only = Input {
        cold_read_bytes: 0,
        repair_record_bytes: 0,
        partial_repair_bytes: 0,
        ..wide_input(5)
    };
    assert!(assess(&report, &read_only).is_err());
}

#[test]
fn checked_arithmetic_rejects_overflow() {
    assert!(add(&[u64::MAX, 1], "x").is_err());
    assert!(mul(u64::MAX, 2, "x").is_err());
    assert!(scale(u64::MAX, u64::MAX, 1, "x").is_err());
    assert!(scale(1, 1, 0, "x").is_err());
    assert!(rate(u64::MAX, u64::MAX, 1, 1).is_err());
    assert!(rate(1, 1, 0, 1).is_err());
    assert!(sets(u64::MAX, 1, 1, u64::MAX).is_err());
    assert!(sets(1, 0, 1, 1).is_err());
    assert_eq!(add(&[1, 2], "x").unwrap(), 3);
    assert_eq!(mul(3, 4, "x").unwrap(), 12);
}

#[test]
fn worker_floors_use_the_checked_capacity_formula_at_eighty_percent() {
    let report = build(20_000, 20, "online");
    let mut input = wide_input(5);
    input.repair_us = 800_000;
    let result = assess(&report, &input).unwrap();
    assert_eq!(result["workers"]["repair_sets_at_80"], json!(1));
    assert_eq!(
        result["workers"]["single_set_meets_repair_cadence"],
        json!(true)
    );
    input.repair_us = 800_001;
    let result = assess(&report, &input).unwrap();
    assert_eq!(result["workers"]["repair_sets_at_80"], json!(2));
    assert_eq!(
        result["workers"]["single_set_meets_repair_cadence"],
        json!(false)
    );
    assert_eq!(result["workers"]["open_plus_repair_sets_at_80"], json!(2));
    assert_eq!(result["workers"]["open_plus_repair_us"], json!(800_008));
    let checked = Report::load(&report).unwrap();
    assert_eq!(checked.control.timer_sets, 1);
    assert_eq!(
        sets(
            checked.history,
            checked.logical,
            checked.repair_seconds,
            2000
        )
        .unwrap(),
        1
    );
}

#[test]
fn balanced_controls_and_repeated_calls_are_stable() {
    let report = build(10_000_000_000, 1_000_000_000, "balanced");
    let before = report.clone();
    let first = assess(&report, &wide_input(6)).unwrap();
    assert_eq!(first, assess(&report, &wide_input(6)).unwrap());
    assert_eq!(report, before);
    assert_eq!(first["control"]["route_bytes"], json!(440));
    assert_eq!(first["control"]["cold_open_bytes"], json!(8_722));
    assert_eq!(first["control"]["catalog_bytes_per_sweep"], json!(1_753));
    assert_eq!(first["control"]["shared_bps"], json!(156_260_625));
    assert_eq!(first["control"]["link_bps"], json!(25));
    assert_eq!(first["control"]["floor_link_bps"], json!(16));
}

#[test]
fn the_planning_contract_is_explicit() {
    let result = assess(&build(20_000, 20, "online"), &wide_input(6)).unwrap();
    for key in [
        "shared_bps",
        "link_bps",
        "fits_with_headroom",
        "fits_quarter_link",
        "control_fits_at_equal_cost",
        "interrupted_shared_bps",
        "planning_only",
    ] {
        assert!(result.get(key).is_some(), "{key}");
    }
    assert_eq!(result["planning_only"], json!(true));
    assert_eq!(result["qualification_evidence"], json!(false));
    assert_eq!(result["deployment_effect"], json!("none"));
    assert_eq!(result["groups"], json!(6));
    assert_eq!(result["required"], json!(4));
    assert_eq!(result["slots"], json!(12));
    assert_eq!(
        result["schema"],
        json!("qoredb-goals/coded-media-full-cost/v1")
    );
    assert!(result["assumptions"].as_array().unwrap().len() >= 8);
}
