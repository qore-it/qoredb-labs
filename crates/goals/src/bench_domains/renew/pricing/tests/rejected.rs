//! Tampered rates, inconsistent arms and arithmetic that must not wrap.
use super::fixture::{self, Arm};
use super::rejection;
use serde_json::{Value, json};

fn shifted(path: &str, delta: i64) -> Value {
    let mut value = Arm::default().value();
    let slot = value.pointer_mut(path).unwrap_or_else(|| panic!("{path}"));
    let current = slot
        .as_u64()
        .unwrap_or_else(|| panic!("{path} is not a number"));
    *slot = json!(current.checked_add_signed(delta).expect("fits"));
    value
}

#[test]
fn tampered_bind_is_refused() {
    let message = rejection(
        &shifted("/pricing/repair/cold_open_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("cold open"), "{message}");
    let message = rejection(
        &shifted("/pricing/repair/cold_record_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("cold open"), "{message}");
}

#[test]
fn tampered_samples_are_refused() {
    let message = rejection(
        &shifted("/pricing/repair/sample_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("repair sample"), "{message}");
    let message = rejection(
        &shifted("/pricing/repair/return_sample_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("return sample"), "{message}");
    let message = rejection(
        &shifted("/pricing/control/repair_sample_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("control repair sample"), "{message}");
}

#[test]
fn tampered_rates_are_refused() {
    for (path, needle) in [
        ("/pricing/repair/foreground_bps", "foreground"),
        ("/pricing/repair/phase_bps", "phases"),
        ("/pricing/repair/return_phase_bps", "phases"),
        ("/pricing/control/shared_bps", "control shared"),
        ("/pricing/control/repair_phase_bps", "control phases"),
        ("/pricing/link_bps", "arm link"),
        ("/pricing/shared_bps", "arm shared"),
        ("/pricing/point/bps", "point rate"),
    ] {
        let message = rejection(&shifted(path, 1), &fixture::input());
        assert!(message.contains(needle), "{path}: {message}");
    }
}

#[test]
fn tampered_budget_and_screens_are_refused() {
    let message = rejection(
        &shifted("/pricing/budget/history_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("history"), "{message}");
    let message = rejection(
        &shifted("/pricing/screens/usable_shared_bps", 1),
        &fixture::input(),
    );
    assert!(message.contains("reserve"), "{message}");
    let message = rejection(
        &shifted("/pricing/screens/quarter_link_bps", 1),
        &fixture::input(),
    );
    assert!(message.contains("reserve"), "{message}");
}

#[test]
fn tampered_geometry_is_refused() {
    let message = rejection(
        &shifted("/pricing/geometry/stored_bytes", 1),
        &fixture::input(),
    );
    assert!(message.contains("group count"), "{message}");
    let message = rejection(
        &shifted("/pricing/geometry/peak_bytes", 10_000),
        &fixture::input(),
    );
    assert!(message.contains("helper peak"), "{message}");
}

#[test]
fn wrong_header_is_refused() {
    let mut value = Arm::default().value();
    value["pricing"]["schema"] = json!("qoredb-goals/other/v1");
    let message = rejection(&value, &fixture::input());
    assert!(message.contains("coded-media-full-cost"), "{message}");

    let mut value = Arm::default().value();
    value["pricing"]["planning_only"] = json!(false);
    assert!(rejection(&value, &fixture::input()).contains("planning"));

    let mut value = Arm::default().value();
    value["groups"] = json!(3);
    value["pricing"]["groups"] = json!(3);
    assert!(rejection(&value, &fixture::input()).contains("4/2"));

    let mut value = Arm::default().value();
    value["pricing"]["required"] = json!(3);
    assert!(rejection(&value, &fixture::input()).contains("required"));

    let mut value = Arm::default().value();
    value["pricing"]["manifest_sha256"] = json!("z".repeat(64));
    assert!(rejection(&value, &fixture::input()).contains("manifest"));

    let mut value = Arm::default().value();
    value["pricing"]["control"]["source"] = json!("prototype-replay");
    let message = rejection(&value, &fixture::input());
    assert!(message.contains("rescheduled"), "{message}");

    let mut value = Arm::default().value();
    value.as_object_mut().unwrap().remove("restart");
    assert!(rejection(&value, &fixture::input()).contains("restart"));

    assert!(rejection(&json!([]), &fixture::input()).contains("arm"));
}

#[test]
fn four_group_media_must_match_the_control() {
    let mut value = Arm::default().value();
    value["pricing"]["geometry"]["group_bytes"] = json!(1_100);
    value["pricing"]["geometry"]["stored_bytes"] = json!(4_400);
    value["pricing"]["geometry"]["largest_piece_bytes"] = json!(1_100);
    value["pricing"]["repair"]["sample_bytes"] = json!(12_193);
    value["pricing"]["repair"]["return_sample_bytes"] = json!(9_993);
    value["pricing"]["repair"]["phase_bps"] = json!(12_193);
    value["pricing"]["repair"]["return_phase_bps"] = json!(9_993);
    value["pricing"]["shared_bps"] = json!(45_482_193);
    assert!(rejection(&value, &fixture::input()).contains("same media"));
}

#[test]
fn a_window_without_a_handback_is_refused() {
    let mut value = Arm::default().value();
    value["pricing"]["budget"]["audit_seconds"] = json!(100);
    assert!(rejection(&value, &fixture::input()).contains("handback"));
}

#[test]
fn inconsistent_input_is_refused() {
    let arm = Arm::default().value();

    let mut input = fixture::input();
    input.first_route_bytes = input.route_bytes + 1;
    assert!(rejection(&arm, &input).contains("route row"));

    let mut input = fixture::input();
    input.first_target_bytes = 1_001;
    assert!(rejection(&arm, &input).contains("prefix payload"));

    let mut input = fixture::input();
    input.first_record_bytes = 701;
    assert!(rejection(&arm, &input).contains("record walk"));

    let mut input = fixture::input();
    input.root_bytes = 0;
    assert!(rejection(&arm, &input).contains("root"));

    let mut input = fixture::input();
    input.witness_bytes = 0;
    assert!(rejection(&arm, &input).contains("witness"));

    let mut input = fixture::input();
    input.repair_us = 0;
    assert!(rejection(&arm, &input).contains("positive"));

    let mut input = fixture::input();
    input.install_read_bytes = 0;
    assert!(rejection(&arm, &input).contains("validation"));
}

#[test]
fn a_shared_directory_must_charge_its_lookups() {
    let arm = Arm::default().six().value();

    let mut input = fixture::six_input();
    input.cold_route_bytes = 0;
    assert!(rejection(&arm, &input).contains("boundary lookups"));

    let mut input = fixture::six_input();
    input.point_route_bytes = 0;
    assert!(rejection(&arm, &input).contains("sparse point"));
}

#[test]
fn huge_input_does_not_wrap() {
    let arm = Arm::default().value();

    let mut input = fixture::input();
    input.root_bytes = u64::MAX;
    assert!(rejection(&arm, &input).contains("overflow"));

    let mut input = fixture::input();
    input.first_peak_bytes = u64::MAX;
    assert!(rejection(&arm, &input).contains("overflow"));

    let mut input = fixture::input();
    input.point_route_bytes = u64::MAX;
    assert!(rejection(&arm, &input).contains("overflow"));

    let mut input = fixture::input();
    input.install_read_bytes = u64::MAX;
    assert!(rejection(&arm, &input).contains("overflow"));

    let mut input = fixture::input();
    input.catalog_added_bytes = u64::MAX;
    assert!(rejection(&arm, &input).contains("overflow"));
}

#[test]
fn huge_arm_rates_do_not_wrap() {
    // A point pass whose scaled rate exceeds u64 refuses instead of wrapping.
    let mut value = Arm::default().value();
    let shard = u64::MAX - 3_000;
    value["pricing"]["point"]["shard_bytes"] = json!(shard);
    value["pricing"]["point"]["total_bytes"] = json!(shard + 1_216);
    let message = rejection(&value, &fixture::input());
    assert!(message.contains("overflow"), "{message}");

    // A catalog that cannot fit inside the repair sample refuses before pricing.
    let mut value = Arm::default().value();
    value["pricing"]["control"]["catalog_bytes_per_sweep"] = json!(u64::MAX);
    let message = rejection(&value, &fixture::input());
    assert!(message.contains("overflow"), "{message}");

    // A point rate that no longer reproduces the pass is refused, not accepted.
    let mut value = Arm::default().value();
    value["pricing"]["budget"]["point_payload_bps"] = json!(u64::MAX);
    let message = rejection(&value, &fixture::input());
    assert!(message.contains("point rate"), "{message}");
}

#[test]
fn a_prefix_target_may_equal_the_whole_group_file() {
    let mut input = fixture::input();
    input.first_target_bytes = 1_000;
    let mut arm = Arm::default().value();
    arm["restart"]["complete_first_page"] = json!(true);
    let priced = super::super::assess(&arm, &input).unwrap();
    assert_eq!(
        super::number(&priced, "/plans/verified_restart/sample_bytes"),
        11_593 + 3_872 + 1_000 + 200 + 500
    );
    assert_eq!(
        priced["plans"]["verified_restart"],
        priced["plans"]["terminal_recheck"]
    );
}

#[test]
fn impossible_capacity_is_not_wrapped() {
    assert!(super::super::arithmetic::capacity(u64::MAX, 1, u64::MAX, u64::MAX).is_err());
}
