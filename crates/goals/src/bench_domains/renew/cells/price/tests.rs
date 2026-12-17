//! Hand-computed lane prices, D040 relay cases and checked overflow.
use super::super::super::pricing::arithmetic::{add, mul, rate};
use super::assess;
use super::case;
use super::prior::{self, Prior};
use qoredb_goals::GoalError;
use serde_json::{Value, json};

fn arm() -> Value {
    json!({
        "groups": 4,
        "pricing": {
            "schema": "qoredb-goals/renewal-restart-price/v1",
            "planning_only": true,
            "groups": 4,
            "required": 2,
            "slots": 8,
            "manifest_sha256": "0".repeat(64),
            "charges":{"bind_bytes":11},
            "budget": {
                "schema": "qoredb-goals/pack-budget/v1",
                "history_bytes": 2_000_000_000_000_000u64,
                "repair_seconds": 1000,
                "audit_seconds": 2000,
                "shared_bps": 4000,
                "link_bps": 750,
                "growth_payload_bps": 100_000_000,
                "point_payload_bps": 4,
                "scan_payload_bps": 2
            },
            "evidence": {"arm": {
                "group_bytes": 1000,
                "logical_bytes": 2_000_000_000_000u64,
                "movement_bps": 10,
                "scan_bps": 2
            }},
            "control": {
                "catalog_bytes_per_sweep": 7,
                "cold_open_bytes": 11,
                "audit_replay_phase_bps": 5,
                "return_phase_bps": 3
            },
            "retained": {
                "route_bytes": 5,
                "witness_bytes": 3,
                "enrollment_at_growth_bps": 13,
                "allocated_delta_bytes": 57344,
                "total_bytes": 37621
            },
            "point": {"bps": 4},
            "plans": {"terminal_recheck": {
                "shared_bps": 7000,
                "link_bps": 190,
                "phase_bps": 6900,
                "sample_bytes": 3400,
                "link_bytes": 95,
                "fits_with_headroom": false,
                "fits_at_150_percent": true,
                "fits_slow_link": true,
                "fits_at_equal_cost": false
            }}
        }
    })
}

fn links(pairs: &[(usize, usize, u64)]) -> [[u64; 8]; 8] {
    let mut matrix = [[0u64; 8]; 8];
    for &(row, column, bytes) in pairs {
        matrix[row][column] = bytes;
    }
    matrix
}

fn bill(
    target: u64,
    held: u64,
    mask: u64,
    lanes: u64,
    target_read: u64,
    written: u64,
    matrix: [[u64; 8]; 8],
) -> Value {
    json!({
        "target": target,
        "held": held,
        "mask": mask,
        "partial_open_bytes":0,
        "lanes": lanes,
        "complete": true,
        "record_bytes": 408,
        "checked_files": 2,
        "checked_parts": 2,
        "missing_parts": 0,
        "target_read_bytes": target_read,
        "donor_reads": if written > 0 { 2 } else { 0 },
        "donor_bytes": 2 * written,
        "written_bytes": written,
        "readback_bytes": written,
        "links": matrix
    })
}

fn set() -> Vec<Value> {
    vec![
        bill(0, 1, 1, 4, 400, 600, links(&[(4, 0, 100)])),
        bill(0, 1, 3, 4, 100, 900, links(&[(4, 0, 100)])),
        bill(0, 1, 0b1111, 4, 0, 1000, links(&[(4, 0, 100)])),
    ]
}

fn number(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn refusal(prior: &Prior, lanes: u64, cases: &[Value]) -> String {
    match case::price(prior, lanes, cases) {
        Err(GoalError::Invalid(message)) => message,
        Err(other) => panic!("expected a refusal, got {other}"),
        Ok(_) => panic!("expected a refusal, got a price"),
    }
}

#[test]
fn hand_computed_interruption_shared_and_screens() {
    let prior = prior::load(&arm()).expect("fixture arm");
    assert_eq!(prior.group_bytes, 1000);
    let out = assess(&arm(), 4, &set(), 4096, 32).expect("a lane price");
    assert_eq!(out["planning_only"], true);
    assert_eq!(out["qualification"], "none");
    assert_eq!(out["independence_proven"], false);
    assert_eq!(out["lanes"], 4);
    assert_eq!(out["devices"], 16);
    assert_eq!(out["allocated_bytes"], 4096);
    assert_eq!(out["files"], 32);
    assert_eq!(number(&out["foreground"], "sum_bps"), 29);

    // First sweep 2,800 + 1,000 reread + 126 metadata, plus 29 foreground and 5 audit.
    let single = &out["single"];
    assert_eq!(number(single, "cases"), 1);
    assert_eq!(number(single, "lost_bytes"), 600);
    assert_eq!(number(single, "donor_bytes"), 1200);
    assert_eq!(number(single, "peak_bytes"), 100);
    assert_eq!(number(single, "link_bps"), 100);
    assert_eq!(number(single, "shared_bps"), 3960);
    assert_eq!(single["fits_1x"], false);
    assert_eq!(single["fits_150"], true);
    assert_eq!(number(single, "fitting_1x_cases"), 0);
    assert_eq!(number(single, "fitting_150_cases"), 1);
    assert_eq!(single["fits_slow_150"], true);
    assert_eq!(single["relay_fits_150"], true);
    assert_eq!(number(single, "relay_bytes"), 0);
    assert_eq!(number(single, "relay_shared_bps"), 3960);
    assert_eq!(number(&single["worst"], "target_read_bytes"), 400);
    assert_eq!(number(&single["worst"], "written_bytes"), 600);
    assert_eq!(number(&single["worst"], "sample_bytes"), 3926);

    let pair = &out["pair"];
    assert_eq!(number(pair, "cases"), 1);
    assert_eq!(number(pair, "lost_bytes"), 900);
    assert_eq!(number(pair, "shared_bps"), 4860);
    assert_eq!(pair["fits_1x"], false);
    assert_eq!(pair["fits_150"], false);

    let group = &out["group"];
    assert_eq!(number(group, "cases"), 1);
    assert_eq!(number(group, "lost_bytes"), 1000);
    assert_eq!(number(group, "shared_bps"), 5160);
    assert_eq!(group["fits_150"], false);
    assert_eq!(group["relay_fits_150"], false);
    assert_eq!(number(group, "relay_bytes"), 0);
    assert_eq!(number(group, "relay_shared_bps"), 5160);
    assert_eq!(group["replacement_bytes_unchanged"], true);
    assert_eq!(out["group_replacement_unchanged"], true);

    // 4H read + 4H write + 4H readback + one route+witness walk.
    assert_eq!(number(&out["split"], "sample_bytes"), 12008);
    assert_eq!(number(&out["split"], "one_time_bps"), 12008);
    assert_eq!(number(&out["split"], "at_growth_bps"), 1);

    assert_eq!(number(&out["d039_terminal"], "shared_bps"), 7000);
    assert_eq!(number(&out["d039_terminal"], "link_bps"), 190);
    assert_eq!(out["d039_terminal"]["fits_at_150_percent"], true);
    assert_eq!(out["approved_independent_prices"], false);
    assert_eq!(out["approved_independent_sites"], false);
    assert_eq!(number(&out["average_file_overhead"], "devices"), 16);
    assert_eq!(
        number(
            &out["average_file_overhead"],
            "allocated_bytes_per_device_ceil"
        ),
        256
    );
}

#[test]
fn one_lane_has_no_pair_and_four_devices() {
    let cases = vec![bill(0, 1, 1, 1, 0, 1000, links(&[(4, 0, 1)]))];
    let out = assess(&arm(), 1, &cases, 4, 4).expect("a one-lane price");
    assert_eq!(out["devices"], 4);
    assert!(out["pair"].is_null());
    assert_eq!(number(&out["single"], "cases"), 1);
    assert_eq!(number(&out["group"], "lost_bytes"), 1000);
    // A mixed input is filtered to the requested lane count.
    let prior = prior::load(&arm()).expect("fixture arm");
    let mixed = [
        bill(0, 1, 1, 1, 400, 600, links(&[])),
        bill(0, 1, 1, 4, 400, 600, links(&[])),
    ];
    assert_eq!(
        case::price(&prior, 4, &mixed)
            .expect("selected lanes")
            .len(),
        1
    );
}

#[test]
fn identical_duplicates_drop_and_changed_duplicates_refuse() {
    let prior = prior::load(&arm()).expect("fixture arm");
    let one = bill(0, 1, 1, 4, 400, 600, links(&[(4, 0, 100)]));
    let bills = case::price(&prior, 4, &[one.clone(), one]).expect("deduplicated");
    assert_eq!(bills.len(), 1);
    // Written 599 with target read 401 still totals one group, but differs.
    let changed = bill(0, 1, 1, 4, 401, 599, links(&[(4, 0, 100)]));
    let message = refusal(
        &prior,
        4,
        &[changed, bill(0, 1, 1, 4, 400, 600, links(&[]))],
    );
    assert!(message.contains("duplicate absence bill"));
}

#[test]
fn absent_totals_donors_and_readback_are_enforced() {
    let prior = prior::load(&arm()).expect("fixture arm");
    let mut short = bill(0, 1, 1, 4, 400, 600, links(&[]));
    short["donor_bytes"] = json!(1201);
    assert!(refusal(&prior, 4, &[short]).contains("two donors"));

    let mut back = bill(0, 1, 1, 4, 400, 600, links(&[]));
    back["readback_bytes"] = json!(601);
    assert!(refusal(&prior, 4, &[back]).contains("readback"));

    let h = bill(0, 1, 1, 4, 400, 601, links(&[]));
    assert!(refusal(&prior, 4, &[h]).contains("total one group"));

    let mut incomplete = bill(0, 1, 1, 4, 400, 600, links(&[]));
    incomplete["complete"] = json!(false);
    assert!(refusal(&prior, 4, &[incomplete]).contains("complete target"));
}

#[test]
fn lanes_masks_and_matrix_shapes_are_enforced() {
    let prior = prior::load(&arm()).expect("fixture arm");
    assert!(refusal(&prior, 8, &[bill(0, 1, 1, 4, 400, 600, links(&[]))]).contains("lane"));
    let mask = bill(0, 1, 0, 4, 400, 600, links(&[]));
    assert!(refusal(&prior, 4, &[mask]).contains("absence mask"));
    assert!(refusal(&prior, 4, &[bill(0, 1, 16, 4, 0, 1000, links(&[]))]).contains("lane mask"));
    let mut matrix = bill(0, 1, 1, 4, 400, 600, links(&[]));
    matrix["links"] = serde_json::to_value(vec![[0u64; 8]; 7]).unwrap();
    assert!(refusal(&prior, 4, &[matrix]).contains("eight rows"));
}

#[test]
fn relay_hand_computations_and_refusals() {
    let prior = prior::load(&arm()).expect("fixture arm");
    // fast = 1.2*750 = 900 B, slow = 0.3*750 = 225 B per unit window.
    let fitting = bill(
        0,
        1,
        1,
        4,
        400,
        600,
        links(&[(4, 0, 500), (5, 0, 10), (4, 1, 10)]),
    );
    let priced = case::price(&prior, 4, &[fitting]).expect("a relayed case");
    assert_eq!(priced[0].relay.group, 520);
    assert_eq!(priced[0].relay.bytes, 275);
    assert_eq!(priced[0].relay.extra, 275);
    assert_eq!(priced[0].relay_shared, 4235);
    assert!(priced[0].relay.fits);

    // Whole-group traffic 910 has a 228 B floor, above the 225 B quarter link.
    let overloaded = bill(0, 1, 1, 4, 400, 600, links(&[(4, 0, 900), (5, 0, 10)]));
    let priced = case::price(&prior, 4, &[overloaded]).expect("an overloaded case");
    assert!(priced[0].relay.group_overloaded);
    assert_eq!(priced[0].relay.bytes, 675);
    assert!(priced[0].relay.fits);

    // One other directed link above 900 B nominal refuses relief entirely.
    let other = bill(
        0,
        1,
        1,
        4,
        400,
        600,
        links(&[(4, 0, 500), (5, 0, 10), (4, 1, 10), (7, 7, 901)]),
    );
    let priced = case::price(&prior, 4, &[other]).expect("an over-nominal case");
    assert!(priced[0].relay.other_over);
    assert_eq!(priced[0].relay.bytes, 275);
    assert!(!priced[0].relay.fits);
}

#[test]
fn each_class_reports_the_worst_case_and_all_origins_must_fit() {
    let mut cases = set();
    cases.push(bill(1, 0, 1, 4, 0, 1000, links(&[(4, 0, 100)])));
    let out = assess(&arm(), 4, &cases, 1024, 8).expect("a two-origin class");
    let single = &out["single"];
    assert_eq!(number(single, "cases"), 2);
    assert_eq!(number(single, "lost_bytes"), 1000);
    assert_eq!(number(single, "donor_bytes"), 2000);
    // The fully absent origin dominates shared, while every origin must fit.
    assert_eq!(number(single, "shared_bps"), 5160);
    assert_eq!(single["fits_1x"], false);
    assert_eq!(single["fits_150"], false);
    assert_eq!(number(single, "fitting_150_cases"), 1);
    assert_eq!(number(&single["worst"], "target"), 1);
    assert_eq!(number(&single["worst"], "target_read_bytes"), 0);
}

#[test]
fn wrong_arm_and_short_history_are_refused() {
    let mut wrong = arm();
    wrong["pricing"]["schema"] = json!("qoredb-goals/other/v1");
    assert!(prior::load(&wrong).is_err());
    let mut short = arm();
    short["pricing"]["budget"]["history_bytes"] = json!(1u64);
    assert!(prior::load(&short).is_err());
    let zero = arm();
    assert!(assess(&zero, 2, &set(), 1, 1).is_err());
    assert!(assess(&zero, 4, &set(), 0, 1).is_err());
}

#[test]
fn existing_handback_dominates_the_repair_phase() {
    let mut prior = prior::load(&arm()).expect("fixture arm");
    prior.handback = 10_000;
    let one = bill(0, 1, 1, 4, 400, 600, links(&[]));
    let priced = case::price(&prior, 4, &[one]).expect("a priced case");
    assert_eq!(priced[0].shared, 29 + 5 + 10_000);
}

#[test]
fn every_ordered_pair_and_mask_class_is_counted_per_lane_count() {
    for lanes in [1u64, 4, 8] {
        let mut cases = Vec::new();
        for target in 0..4 {
            for held in 0..4 {
                if held == target {
                    continue;
                }
                for mask in 1u64..(1 << lanes) {
                    if mask.count_ones() > 2 && mask != (1 << lanes) - 1 {
                        continue;
                    }
                    cases.push(bill(target, held, mask, lanes, 500, 500, links(&[])));
                }
            }
        }
        assert_eq!(
            cases.len(),
            match lanes {
                1 => 12,
                4 => 132,
                _ => 444,
            }
        );
        let out = assess(&arm(), usize::try_from(lanes).unwrap(), &cases, 1024, 8)
            .expect("a complete lane grid");
        assert_eq!(number(&out["single"], "cases"), 12 * lanes);
        if lanes == 1 {
            assert!(out["pair"].is_null());
        } else {
            assert_eq!(number(&out["pair"], "cases"), 6 * lanes * (lanes - 1));
        }
        assert_eq!(number(&out["group"], "cases"), 12);
    }
}

#[test]
fn checked_arithmetic_refuses_overflow() {
    assert!(add(&[u64::MAX, 1], "test sum").is_err());
    assert!(mul(2, u64::MAX, "test product").is_err());
    assert!(rate(u64::MAX, 2_000_000_000_000_000, 1, 1).is_err());
    let mut huge = bill(0, 1, 1, 4, u64::MAX - 1, 2, links(&[]));
    huge["donor_bytes"] = json!(4);
    let prior = prior::load(&arm()).expect("fixture arm");
    assert!(case::price(&prior, 4, &[huge]).is_err());
}
