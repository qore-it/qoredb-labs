//! Known schedules computed by hand from the documented charges.
use super::fixture::{self, Arm};
use super::{flag, number, price};
use serde_json::Value;

fn texts(value: &Value, path: &str) -> usize {
    value
        .pointer(path)
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_else(|| panic!("missing {path}"))
}

/// Four groups: one bind, 8 ranges, 1,000 B groups and 257 B per extra turn.
#[test]
fn four_group_schedule_is_exact() {
    let priced = price(&Arm::default(), &fixture::input());
    assert_eq!(number(&priced, "/normal_shared_bps"), 45_481_593);
    assert_eq!(number(&priced, "/verified_restart_shared_bps"), 45_487_222);
    assert_eq!(number(&priced, "/full_restart_shared_bps"), 45_488_922);
    assert_eq!(number(&priced, "/link_bps"), 900);
    assert_eq!(number(&priced, "/charges/bind_bytes"), 3_872);
    assert_eq!(number(&priced, "/charges/record_walk_removed_bytes"), 700);
    assert_eq!(number(&priced, "/charges/body_bytes"), 7_521);
    assert_eq!(number(&priced, "/charges/directory_bytes"), 700);
    assert_eq!(number(&priced, "/charges/complete_renewal_bytes"), 11_593);
    assert_eq!(number(&priced, "/plans/normal/sample_bytes"), 11_593);
    assert_eq!(
        number(&priced, "/plans/verified_restart/sample_bytes"),
        17_222
    );
    assert_eq!(number(&priced, "/plans/full_restart/sample_bytes"), 18_922);
    assert_eq!(
        number(&priced, "/interrupt/total_repeat_bytes"),
        5_629,
        "one bind and extra turn plus the first unit's target, route and witness"
    );
    assert_eq!(number(&priced, "/plans/full_restart/link_bps"), 1_100);
    assert_eq!(
        number(&priced, "/full_restart/repeat_bytes_over_verified"),
        1_700
    );
    assert!(flag(&priced, "/plans/verified_restart/fits_with_headroom"));
    assert!(flag(&priced, "/fits_with_headroom"));
    assert!(flag(&priced, "/fits_at_150_percent"));
    assert!(flag(&priced, "/fits_slow_link"));
    assert!(flag(&priced, "/plans/normal_fits_with_headroom"));
}

#[test]
fn ordinary_targeted_alternative_keeps_the_control_bind() {
    let arm = Arm::default();
    let priced = price(&arm, &fixture::input());
    let control = arm.value();
    let control_sample = number(&control, "/pricing/control/repair_sample_bytes");
    assert_eq!(control_sample, 8_021);
    assert_eq!(number(&priced, "/ordinary_targeted/sample_bytes"), 10_978);
    assert_eq!(
        number(&priced, "/ordinary_targeted/repeat_bytes_over_control"),
        2_957
    );
    assert_eq!(
        number(&priced, "/ordinary_targeted/sample_bytes"),
        control_sample + 500 + 257 + 2 * 800 + 600
    );
    assert_eq!(number(&priced, "/plans/ordinary_targeted/link_bps"), 1_050);
    let wider = price(&arm.six(), &fixture::six_input());
    assert_eq!(
        wider["plans"]["ordinary_targeted"]["shared_bps"],
        priced["plans"]["ordinary_targeted"]["shared_bps"]
    );
}

#[test]
fn renewed_binds_cost_more_than_one() {
    let priced = price(&Arm::default(), &fixture::input());
    let normal = number(&priced, "/plans/normal/shared_bps");
    let verified = number(&priced, "/plans/verified_restart/shared_bps");
    let full = number(&priced, "/plans/full_restart/shared_bps");
    assert!(normal < verified && verified < full);
    assert_eq!(
        verified - normal,
        number(&priced, "/interrupt/total_repeat_bytes")
    );
}

/// Six groups: two boundary lookups on the bind and routing on every sparse frame.
#[test]
fn six_group_schedule_includes_sparse_routing() {
    let arm = Arm::default().six();
    let priced = price(&arm, &fixture::six_input());
    assert_eq!(number(&priced, "/point/route_bytes"), 150);
    assert_eq!(number(&priced, "/point/total_bytes"), 4_382);
    assert_eq!(number(&priced, "/point/bps"), 87_640_000);
    assert!(!flag(&priced, "/point/reproduces_arm_pass"));
    assert_eq!(number(&priced, "/charges/bind_bytes"), 4_122);
    assert_eq!(number(&priced, "/charges/directory_bytes"), 1_700);
    assert_eq!(number(&priced, "/plans/normal/sample_bytes"), 12_743);
    assert_eq!(
        number(&priced, "/plans/verified_restart/sample_bytes"),
        18_622
    );
    assert_eq!(number(&priced, "/plans/full_restart/sample_bytes"), 21_422);
    assert_eq!(number(&priced, "/normal_shared_bps"), 88_802_743);
    assert_eq!(number(&priced, "/verified_restart_shared_bps"), 88_808_622);
    assert_eq!(number(&priced, "/full_restart_shared_bps"), 88_811_422);
    assert_eq!(number(&priced, "/link_bps"), 500);
    assert_eq!(number(&priced, "/plans/full_restart/link_bps"), 800);
    assert!(flag(&priced, "/fits_at_equal_cost"));
    assert!(flag(&priced, "/fits_at_150_percent"));
    assert!(!flag(&priced, "/domain/decodable_if_folded"));
    assert_eq!(number(&priced, "/retained/directory_bytes"), 1_700);
    assert_eq!(number(&priced, "/retained/directory_per_range_bytes"), 213);
    assert_eq!(number(&priced, "/retained/directory_vs_coded_bps"), 4_048);
}

#[test]
fn direct_four_reproduces_the_measured_point_pass() {
    let priced = price(&Arm::default(), &fixture::input());
    assert_eq!(number(&priced, "/point/route_bytes"), 0);
    assert!(flag(&priced, "/point/reproduces_arm_pass"));
    assert_eq!(number(&priced, "/point/bps"), 44_320_000);
    // Dense point traffic is unchanged, so the foreground rate is the arm's.
    assert_eq!(number(&priced, "/point/foreground_bps"), 44_470_000);
}

/// The inclusion paths are part of the measured route bytes and are never re-derived.
#[test]
fn route_proofs_are_not_rederived() {
    let arm = Arm::default();
    let mut input = fixture::input();
    input.route_bytes = 9_000;
    input.first_route_bytes = 4_500;
    let priced = price(&arm, &input);
    assert_eq!(number(&priced, "/charges/route_bytes"), 9_000);
    assert_eq!(number(&priced, "/interrupt/first_route_bytes"), 4_500);
    assert_eq!(number(&priced, "/charges/directory_bytes"), 9_500);
    assert_eq!(
        number(&priced, "/plans/normal/sample_bytes"),
        7_521 + 3_872 + 9_000
    );
    assert_eq!(
        number(&priced, "/plans/verified_restart/sample_bytes"),
        7_521 + 3_872 + 9_000 + 3_872 + 800 + 4_500 + 500 + 257
    );
}

#[test]
fn cold_page_floor_is_a_separate_sensitivity() {
    let priced = price(&Arm::default(), &fixture::input());
    assert_eq!(number(&priced, "/cold_page/bind_pages"), 1);
    assert_eq!(
        number(&priced, "/cold_page/bind_at_page_floor_bytes"),
        4_096
    );
    assert_eq!(number(&priced, "/cold_page/padding_bytes"), 224);
    assert_eq!(
        number(&priced, "/cold_page/verified_restart_shared_bps"),
        45_487_670
    );
    assert_eq!(number(&priced, "/cold_page/normal_shared_bps"), 45_481_817);
    assert_eq!(number(&priced, "/cold_page/extra_bps"), 448);
    assert!(flag(&priced, "/cold_page/fits_with_headroom"));
}

#[test]
fn retained_table_and_catalog_growth_are_reported_not_charged() {
    let priced = price(&Arm::default(), &fixture::input());
    assert_eq!(number(&priced, "/retained/root_bytes"), 300);
    assert_eq!(number(&priced, "/retained/route_bytes"), 200);
    assert_eq!(number(&priced, "/retained/witness_bytes"), 500);
    assert_eq!(number(&priced, "/retained/directory_bytes"), 700);
    assert_eq!(number(&priced, "/retained/directory_per_range_bytes"), 88);
    assert_eq!(number(&priced, "/retained/directory_vs_coded_bps"), 1_750);
    assert_eq!(number(&priced, "/retained/catalog_added_bytes"), 1_234);
    assert_eq!(
        number(&priced, "/retained/catalog_added_vs_coded_bps"),
        3_085
    );
    // Growth is not part of any renewal sample.
    assert_eq!(number(&priced, "/plans/normal/sample_bytes"), 11_593);
    assert_eq!(number(&priced, "/retained/total_bytes"), 1_040);
    assert_eq!(
        number(&priced, "/charges/installation_bytes"),
        4_272 + 4_000 + 3_521 + 1_040
    );
    assert_eq!(
        number(&priced, "/retained/enrollment_at_growth_bps"),
        128_330
    );
}

#[test]
fn screens_and_domain_are_checked() {
    let priced = price(&Arm::default(), &fixture::input());
    assert_eq!(number(&priced, "/screens/usable_shared_bps"), 6_400_000_000);
    assert_eq!(number(&priced, "/screens/usable_link_bps"), 320_000_000);
    assert_eq!(number(&priced, "/screens/quarter_link_bps"), 80_000_000);
    assert_eq!(
        number(&priced, "/screens/shared_phase_budget_bps"),
        6_400_000_000 - 45_470_000
    );
    assert_eq!(
        number(&priced, "/screens/shared_capacity_bytes"),
        6_400_000_000 - 45_470_000
    );
    assert_eq!(
        number(&priced, "/screens/verified_shared_margin_bytes"),
        6_400_000_000 - 45_470_000 - 17_222
    );
    assert_eq!(number(&priced, "/screens/link_capacity_bytes"), 320_000_000);
    assert_eq!(
        number(&priced, "/screens/verified_link_margin_bytes"),
        320_000_000 - 900
    );
    assert!(flag(&priced, "/screens/first_target_fits_shared_margin"));
    assert_eq!(
        number(&priced, "/screens/equal_cost/shared_bps"),
        8_000_000_000
    );
    assert_eq!(
        number(&priced, "/screens/provision_150/shared_bps"),
        12_000_000_000
    );
    assert_eq!(
        number(
            &priced,
            "/screens/provision_150/extra_shared_capacity_bytes"
        ),
        3_200_000_000
    );
    assert_eq!(
        number(&priced, "/domain/survivors_if_folded_onto_four_sites"),
        2
    );
    assert!(flag(&priced, "/domain/decodable_if_folded"));
}

#[test]
fn planning_only_flags_and_evidence_are_present() {
    let priced = price(&Arm::default(), &fixture::input());
    assert!(flag(&priced, "/planning_only"));
    assert!(!flag(&priced, "/qualification_evidence"));
    assert_eq!(
        priced.pointer("/schema").and_then(Value::as_str),
        Some("qoredb-goals/renewal-restart-price/v1")
    );
    assert_eq!(
        priced.pointer("/manifest_sha256").and_then(Value::as_str),
        Some("a".repeat(64).as_str())
    );
    assert_eq!(number(&priced, "/evidence/restart/repeat_bytes"), 3_000);
    assert_eq!(number(&priced, "/evidence/recorded/shared_bps"), 45_481_793);
    assert!(flag(&priced, "/evidence/recorded/bundle_reproduced"));
    assert!(texts(&priced, "/assumptions") >= 16);
    assert!(texts(&priced, "/formulas") >= 12);
    assert!(texts(&priced, "/omissions") >= 10);
    assert!(texts(&priced, "/counterexamples") >= 3);
    assert!(flag(&priced, "/validation/donor_checks_deferred"));
    assert!(!flag(
        &priced,
        "/validation/absent_donor_counted_as_verified"
    ));
}

#[test]
fn shared_margin_is_net_of_the_detached_charges() {
    let priced = price(&Arm::default().six(), &fixture::six_input());
    // 6.4 GB/s usable, less 87,790,000 B/s of movement, scan and sparse point,
    // less 1,000,000 B/s of independent audit replay.
    let net = 6_400_000_000 - 87_790_000 - 1_000_000;
    assert_eq!(number(&priced, "/screens/shared_phase_budget_bps"), net);
    assert_eq!(number(&priced, "/screens/shared_capacity_bytes"), net);
    assert_eq!(
        number(&priced, "/screens/verified_shared_margin_bytes"),
        net - 18_622
    );
    assert_eq!(
        number(&priced, "/screens/shared_margin_bps"),
        6_400_000_000 - 88_808_622
    );
    assert_eq!(number(&priced, "/screens/shared_shortfall_bps"), 0);
    assert!(flag(&priced, "/screens/first_target_fits_shared_margin"));
}

#[test]
fn worker_sets_scale_with_service_time() {
    let arm = Arm {
        history: 2_000_000_000_000,
        ..Arm::default()
    };
    let mut input = fixture::input();
    input.restart_us = 400;
    input.repair_us = 800;
    input.full_us = 700;
    let priced = price(&arm, &input);
    assert_eq!(number(&priced, "/workers/two_call_us"), 1_600);
    assert_eq!(number(&priced, "/workers/full_call_us"), 1_100);
    assert_eq!(number(&priced, "/workers/repair_sets_at_80"), 2_000);
    assert_eq!(
        number(&priced, "/workers/restart_sets_per_audit_at_80"),
        500
    );
    assert_eq!(number(&priced, "/workers/verified_sets_at_80"), 4_000);
    assert_eq!(number(&priced, "/workers/uninterrupted_sets_at_80"), 2_750);
    assert!(!flag(
        &priced,
        "/workers/verified_single_set_meets_repair_cadence"
    ));
    assert_eq!(number(&priced, "/workers/utilization_percent"), 80);
}
