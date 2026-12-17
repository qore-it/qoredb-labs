//! Known schedules, tampering and negative regimes for the 4/2 budget.
use qoredb_goals::GoalError;
use serde_json::{Value, json};

/// The 128-range high-point renewal arm captured on 2026-12-16.
fn arm() -> Value {
    json!({
        "groups": 4, "required": 2, "slots": 8,
        "pricing": {
            "schema": "qoredb-goals/renewal-restart-price/v1",
            "planning_only": true,
            "qualification_evidence": false,
            "link_bps": 288_705_137u64,
            "budget": {
                "schema": "qoredb-goals/pack-budget/v1",
                "history_bytes": 2_000_000_000_000_000u64,
                "repair_seconds": 604_800,
                "audit_seconds": 2_592_000,
                "shared_bps": 8_000_000_000u64,
                "link_bps": 750_000_000u64,
                "point_payload_bps": 4_100_000_000u64,
                "growth_payload_bps": 100_000_000u64
            },
            "control": {
                "coded_bytes": 4_393_576,
                "group_bytes": 1_098_394,
                "cold_open_bytes": 44_020,
                "route_bytes": 504,
                "catalog_bytes_per_sweep": 53_688,
                "return_phase_bps": 720_015_151u64,
                "audit_replay_phase_bps": 15_588_455u64,
                "peak_link_bytes": 274_636
            },
            "charges": {
                "body_bytes": 4_447_264,
                "control_body_bytes": 4_447_264,
                "sweep_overhead_bytes": 1_065,
                "record_walk_removed_bytes": 52_224,
                "control_bind_bytes": 44_020u64
            },
            "point": {
                "shard_bytes": 2_184_140,
                "proof_bytes": 313_344,
                "visit_bytes": 181_248,
                "total_bytes": 2_678_732,
                "bps": 3_491_338_476u64,
                "foreground_bps": 4_269_053_090u64
            },
            "plans": {
                "normal": {"sample_bytes": 4_513_218u64},
                "verified_restart": {
                    "sample_bytes": 4_576_602u64,
                    "link_bps": 288_705_137u64
                },
                "terminal_recheck": {"sample_bytes": 5_692_606u64}
            },
            "ordinary_targeted": {"sample_bytes": 4_571_471u64},
            "validation": {
                "target_prefix_bytes": 17_143u64,
                "first_record_bytes": 816u64,
                "handback_return_bps": 741_116_411u64,
                "independent_audit_bps": 15_588_455u64
            },
            "retained": {"enrollment_at_growth_bps": 145_642_408u64},
            "workers": {"restart_us": 3_252u64, "repair_us": 753_806u64},
            "evidence": {
                "arm": {
                    "movement_bps": 731_881_524u64,
                    "scan_bps": 45_833_090u64,
                    "logical_bytes": 3_145_728u64,
                    "ranges": 128,
                    "history_bytes": 2_000_000_000_000_000u64,
                    "record_walk_bytes": 52_224u64
                }
            }
        }
    })
}

fn price(arm: &Value, files: u64, late: bool) -> Value {
    super::price(arm, files, late, 2_184_140, 283_209).expect("a valid arm prices")
}

fn number(value: &Value, key: &str) -> u64 {
    value[key]
        .as_u64()
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn refuse(arm: &Value, files: u64, late: bool) -> String {
    match super::price(arm, files, late, 2_184_140, 283_209) {
        Err(GoalError::Invalid(message)) => message,
        Err(other) => panic!("expected a refusal, got {other}"),
        Ok(_) => panic!("expected a refusal, got a price"),
    }
}

#[test]
fn late_128_range_matches_the_documented_prediction() {
    let late = price(&arm(), 104, true);
    assert_eq!(number(&late, "prefix_bytes"), 1_098_394);
    assert_eq!(number(&late, "digest_wire_bytes"), 8_120);
    assert_eq!(number(&late, "raw_wire_bytes"), 1_103_186);
    assert_eq!(number(&late, "direct_bps"), 10_268_870_090);
    let digest = number(&late, "digest_bps");
    assert!(
        (9_120_000_000..=9_125_000_000).contains(&digest),
        "{digest}"
    );
    let enrolled = number(&late, "with_enrollment_bps");
    assert!(
        (9_266_000_000..=9_270_000_000).contains(&enrolled),
        "{enrolled}"
    );
    assert_eq!(enrolled, digest + 145_642_408);
    assert_eq!(
        number(&late, "local_enrollment_bps"),
        (1_098_394u64 * 100_000_000).div_ceil(3_145_728)
    );
    let floor = number(&late, "local_floor_bps");
    assert!((3_460_000_000..=3_468_000_000).contains(&floor), "{floor}");
    assert_eq!(late["fits_150"], json!(true));
    assert_eq!(late["fits_1x"], json!(false));
    assert_eq!(late["fits_quarter_link"], json!(false));
    assert_eq!(late["independence_proven"], json!(false));
    assert_eq!(late["qualification"], json!("none"));
    assert_eq!(late["planning_only"], json!(true));
    assert!(number(&late, "raw_bps") > number(&late, "direct_bps"));
    assert!(number(&late, "collapsed_bps") > digest);
    assert_eq!(late["collapsed_sample_bytes"], 5_692_606 + 8_120);
    assert_eq!(late["collapsed_fits_150"], false);
}

#[test]
fn early_uses_the_verified_prefix_and_recorded_control() {
    let early = price(&arm(), 8, false);
    assert_eq!(number(&early, "prefix_bytes"), 17_143);
    assert_eq!(number(&early, "digest_wire_bytes"), 112 + 77 * 8);
    assert_eq!(number(&early, "raw_wire_bytes"), 112 + 45 * 8 + 17_143);
    assert_eq!(number(&early, "direct_bps"), 9_095_695_099);
    assert_eq!(number(&early, "ordinary_bps"), 9_090_301_247);
    assert_eq!(number(&early, "ordinary_sample_bytes"), 4_571_471);
    assert!(number(&early, "digest_bps") < number(&early, "direct_bps"));
    assert!(number(&early, "raw_bps") > number(&early, "direct_bps"));
    assert!(number(&early, "local_floor_bps") < number(&early, "local_demand_bps"));
}

#[test]
fn terminal_ordinary_rechecks_the_whole_prefix() {
    let late = price(&arm(), 104, true);
    let expected = 4_447_264 + 2 * 44_020 + 1_065 + 2 * 1_098_394 + 52_224;
    assert_eq!(number(&late, "ordinary_sample_bytes"), expected);
    assert!(number(&late, "ordinary_bps") > number(&late, "digest_bps"));
}

#[test]
fn late_never_beats_its_own_early_continuation() {
    assert!(
        number(&price(&arm(), 104, true), "digest_bps")
            > number(&price(&arm(), 104, false), "digest_bps")
    );
}

#[test]
fn the_price_is_reproducible() {
    let a = price(&arm(), 104, true);
    let b = price(&arm(), 104, true);
    assert_eq!(a, b);
}

#[test]
fn enrollment_can_break_the_one_and_a_half_screen() {
    let mut heavy = arm();
    heavy["pricing"]["retained"]["enrollment_at_growth_bps"] = json!(500_000_000u64);
    let priced = price(&heavy, 104, true);
    assert_eq!(priced["fits_150"], json!(false));
    assert_eq!(
        number(&priced, "with_enrollment_bps"),
        number(&price(&arm(), 104, true), "digest_bps") + 500_000_000
    );
}

#[test]
fn break_even_is_reported_as_a_ratio() {
    let late = price(&arm(), 104, true);
    let ratio = number(&late["break_even"], "price_ratio_ppm");
    assert!(ratio > 0 && ratio < 1_000_000);
    assert_eq!(
        late["break_even"]["local_must_be_cheaper_per_bps"],
        json!(true)
    );
}

#[test]
fn zero_and_negative_inputs_are_refused() {
    assert!(refuse(&arm(), 0, true).contains("at least one file"));
    assert!(
        super::price(&arm(), 1, true, 0, 283_209)
            .expect_err("zero point")
            .to_string()
            .contains("shard bytes")
    );
    assert!(
        super::price(&arm(), 1, true, 2_184_140, 0)
            .expect_err("zero helper")
            .to_string()
            .contains("directed load")
    );
    let mut negative = arm();
    negative["pricing"]["validation"]["target_prefix_bytes"] = json!(-1);
    assert!(refuse(&negative, 8, false).contains("target prefix"));
}

#[test]
fn overflowing_wires_and_rates_are_refused() {
    assert!(refuse(&arm(), u64::MAX, true).contains("digest wire overflow"));
    let err = super::price(&arm(), 1, true, u64::MAX, 283_209).expect_err("point overflow");
    assert!(err.to_string().contains("overflow"), "{err}");
    let err = super::price(&arm(), 1, true, 2_184_140, u64::MAX).expect_err("link overflow");
    assert!(err.to_string().contains("overflow"), "{err}");
}

#[test]
fn a_tampered_arm_is_refused() {
    let mut tampered = arm();
    tampered["pricing"]["planning_only"] = json!(false);
    assert!(refuse(&tampered, 104, true).contains("planning only"));

    let mut tampered = arm();
    tampered["pricing"]["qualification_evidence"] = json!(true);
    assert!(refuse(&tampered, 104, true).contains("qualification"));

    let mut tampered = arm();
    tampered["pricing"]["schema"] = json!("qoredb-goals/other/v1");
    assert!(refuse(&tampered, 104, true).contains("renewal-restart-price"));

    let mut tampered = arm();
    tampered["groups"] = json!(5);
    assert!(refuse(&tampered, 104, true).contains("four-group"));

    let mut tampered = arm();
    tampered["pricing"]["control"]["coded_bytes"] = json!(4_393_577);
    assert!(refuse(&tampered, 104, true).contains("four-group body"));

    let mut tampered = arm();
    tampered["pricing"]["validation"]["target_prefix_bytes"] = json!(2_000_000);
    assert!(refuse(&tampered, 104, false).contains("outside one group"));

    let mut tampered = arm();
    tampered["pricing"]["charges"]["sweep_overhead_bytes"] = json!(1_066);
    assert!(refuse(&tampered, 104, true).contains("57 plus two markers"));

    let mut tampered = arm();
    tampered["pricing"]["ordinary_targeted"]["sample_bytes"] = json!(1);
    assert!(refuse(&tampered, 8, false).contains("recorded control"));

    let mut tampered = arm();
    tampered["pricing"]["plans"]["normal"]["sample_bytes"] = json!(500);
    tampered["pricing"]["plans"]["verified_restart"]["sample_bytes"] = json!(1_000);
    tampered["pricing"]["plans"]["terminal_recheck"]["sample_bytes"] = json!(2_000);
    assert!(refuse(&tampered, 8, false).contains("digest sample underflow"));
}
