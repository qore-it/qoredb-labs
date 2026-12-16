//! The documented scrub shape, its exact charges and its strict evidence.
use super::charge::{self, Damage, Sweep};
use super::report::{MemberWork, Phase, Status};
use super::{MEMBERS, RECORD_BYTES, ROUTE_BYTES, fixture, validate, validate_recorded};
use crate::check_store::placement::seed;
use serde_json::{Value, json};

fn objects() -> Vec<crate::check_store::placement::Object> {
    seed::objects([0x5au8; 16]).expect("fixture objects")
}

fn reply(status: &Status) -> Value {
    serde_json::to_value(status).expect("status JSON")
}

fn parsed(status: &Status) -> Result<Status, String> {
    Status::parse(reply(status)).map_err(|error| error.to_string())
}

fn rejected(status: &Status) -> bool {
    parsed(status).is_err()
}

fn checked(charge: &charge::Charge) -> u64 {
    charge.members.iter().map(|member| member.checked).sum()
}

fn created(charge: &charge::Charge) -> u64 {
    charge.members.iter().map(|member| member.created).sum()
}

fn written(charge: &charge::Charge) -> u64 {
    charge
        .members
        .iter()
        .map(|member| member.written_bytes)
        .sum()
}

#[test]
fn the_reply_carries_seventeen_fields_and_two_eight_member_records() {
    let healthy = fixture().healthy;
    assert!(parsed(&healthy).is_ok());
    let mut value = reply(&healthy);
    value.as_object_mut().expect("object").remove("passes");
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["extra"] = json!(1);
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["phase"] = json!("running");
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["work"]["members"].as_array_mut().unwrap().pop();
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["work"]["members"][0]["extra"] = json!(0);
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["return_work"]["members"] = json!([]);
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["interval_ms"] = json!(0);
    assert!(Status::parse(value).is_err());
    let mut value = reply(&healthy);
    value["held_group"] = json!(4);
    assert!(Status::parse(value).is_err());
    let mut waiting = fixture().held;
    waiting.passes = 1;
    assert!(rejected(&waiting));
    let mut idle = fixture().idle;
    idle.work = fixture().healthy.work;
    assert!(rejected(&idle));
    let mut complete = fixture().complete;
    complete.verified_ranges = 0;
    assert!(rejected(&complete));
    assert_eq!(MEMBERS, 8);
}

#[test]
fn repair_occurs_only_once_even_if_the_operator_starts_more_sweeps() {
    let objects = objects();
    let work = charge::charge(
        &objects,
        Sweep::Healthy {
            sweeps: 3,
            prefix: 6,
            damage: Some(Damage { range: 1, role: 3 }),
        },
    )
    .unwrap();
    assert_eq!(work.scanned_ranges, 54);
    assert_eq!(work.members[charge::role_slot(&objects[0], 3)].repaired, 1);
    assert_eq!(written(&work), objects[0].piece());
    assert!(
        charge::charge(
            &objects,
            Sweep::Healthy {
                sweeps: u64::MAX,
                prefix: 1,
                damage: None
            }
        )
        .is_err()
    );
}

#[test]
fn a_persisted_status_requires_nullable_fields_and_bounded_work() {
    for key in ["interval_ms", "held_group"] {
        let mut raw = reply(&fixture().disabled);
        raw.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Status>(raw).is_err());
    }
    let mut broken = fixture();
    broken.healthy.work.members[0].checked = u64::MAX;
    assert!(validate(true, Some(broken)).is_err());
    let mut broken = fixture();
    broken.healthy.work.work_us = u64::MAX;
    assert!(validate(true, Some(broken)).is_err());
    let mut broken = fixture();
    broken.directory_bytes -= 1;
    assert!(validate(true, Some(broken)).is_err());
}

#[test]
fn a_healthy_sweep_checks_four_roles_of_every_range() {
    let objects = objects();
    let half = charge::half(&objects).expect("halves");
    let one = charge::charge(
        &objects,
        Sweep::Healthy {
            sweeps: 1,
            prefix: 0,
            damage: None,
        },
    )
    .expect("one sweep");
    assert_eq!(one.scanned_ranges, 16);
    assert_eq!(one.shard_bytes, half);
    assert_eq!(one.record_bytes, 16 * RECORD_BYTES);
    assert_eq!(one.route_bytes, 2 * ROUTE_BYTES);
    assert_eq!(one.pair_checks, 16);
    assert_eq!(one.pair_rejections, 0);
    assert_eq!(checked(&one), 64);
    assert_eq!(written(&one), 0);
    assert_eq!(
        one.members.iter().map(|m| m.read_bytes).sum::<u64>(),
        4 * half,
        "four role pieces of every range were not read"
    );
    let three = charge::charge(
        &objects,
        Sweep::Healthy {
            sweeps: 2,
            prefix: 3,
            damage: None,
        },
    )
    .expect("two and a part");
    assert_eq!(three.scanned_ranges, 35);
    assert_eq!(three.shard_bytes, 2 * half + three_prefix(&objects, 3));
    assert_eq!(three.record_bytes, 35 * RECORD_BYTES);
    assert_eq!(three.route_bytes, 5 * ROUTE_BYTES);
    assert_eq!(three.pair_checks, 35);
    assert_eq!(checked(&three), 4 * 35);
}

fn three_prefix(objects: &[crate::check_store::placement::Object], prefix: usize) -> u64 {
    objects[..prefix].iter().map(|object| object.piece()).sum()
}

#[test]
fn a_tampered_role_costs_its_own_pair_attempts() {
    let objects = objects();
    for role in 0..4u8 {
        let charge = charge::charge(
            &objects,
            Sweep::Healthy {
                sweeps: 1,
                prefix: 0,
                damage: Some(Damage { range: 2, role }),
            },
        )
        .expect("damaged sweep");
        let slot = charge::role_slot(&objects[1], role);
        assert_eq!(charge.members[slot].damaged, 1);
        assert_eq!(charge.members[slot].repaired, 1);
        assert_eq!(charge.members[slot].readback_bytes, objects[1].piece());
        assert_eq!(
            charge.pair_checks - 16,
            match role {
                0 => 2,
                1 => 1,
                _ => 0,
            },
            "role {role} adds its own rejected pair attempts"
        );
        assert_eq!(
            charge.pair_rejections,
            match role {
                0 => 2,
                1 => 1,
                _ => 0,
            }
        );
        assert_eq!(written(&charge), objects[1].piece());
    }
}

#[test]
fn the_withheld_pass_reads_three_groups_and_creates_the_emptied_one() {
    let objects = objects();
    let half = charge::half(&objects).expect("halves");
    let held = charge::charge(
        &objects,
        Sweep::Withheld {
            withheld: 3,
            emptied: 1,
        },
    )
    .expect("withheld pass");
    assert_eq!(held.scanned_ranges, 16);
    assert_eq!(held.shard_bytes, half);
    assert_eq!(held.route_bytes, 2 * ROUTE_BYTES);
    assert_eq!(held.pair_checks, 16);
    assert_eq!(held.pair_rejections, 0);
    assert_eq!(checked(&held), 48, "three of four roles were not read");
    assert_eq!(created(&held), 16, "the emptied group was not rebuilt");
    assert_eq!(written(&held), half);
    for (slot, member) in held.members.iter().enumerate() {
        if slot / 2 == 3 {
            assert_eq!(*member, MemberWork::default(), "the held group was read");
        }
        if slot / 2 == 1 {
            assert_eq!(
                member.missing, member.checked,
                "the emptied slot was not missing"
            );
        }
    }
}

#[test]
fn the_return_reads_the_held_role_and_one_helper_without_writing() {
    let objects = objects();
    let returned = charge::charge(&objects, Sweep::Returned { returned: 3 }).expect("return");
    assert_eq!(returned.scanned_ranges, 16);
    assert_eq!(returned.pair_checks, 16);
    assert_eq!(
        checked(&returned),
        32,
        "two roles of every range were not read"
    );
    assert_eq!(written(&returned), 0);
    let half = charge::half(&objects).expect("halves");
    assert_eq!(
        returned.members.iter().map(|m| m.read_bytes).sum::<u64>(),
        2 * half,
        "the return did not read exactly one held piece and one helper"
    );
    for object in &objects {
        let target = charge::role_of(object, 3);
        assert_eq!(tier_group(object, target), 3, "the held role moved group");
        let helper = charge::helper_of(object, 3);
        assert_ne!(helper, target);
        assert_eq!(helper, if target == 0 { 1 } else { 0 });
        assert_ne!(tier_group(object, helper), 3);
    }
}

fn tier_group(object: &crate::check_store::placement::Object, role: u8) -> u8 {
    crate::check_store::tier_code::group(&object.digest, role)
}

#[test]
fn the_fixture_round_trips_and_every_tampered_field_is_refused() {
    let observation = fixture();
    validate(true, Some(observation.clone())).expect("fixture evidence");
    let broken: [fn(&mut super::Observation); 26] = [
        |o| o.objects[3].length += 1,
        |o| o.healthy.passes += 1,
        |o| o.healthy.work.shard_bytes += 1,
        |o| o.healthy.work.members[0].checked += 1,
        |o| o.healthy.work.route_bytes -= ROUTE_BYTES,
        |o| o.healthy.through = 4,
        |o| o.repaired.work.members[0].repaired += 1,
        |o| o.held.passes = 1,
        |o| o.held.held_group = Some(0),
        |o| o.held.through = 8,
        |o| o.complete.return_work.members[0].read_bytes += 1,
        |o| o.complete.passes = 2,
        |o| o.degraded_mask = 0xff,
        |o| o.idle.work = o.healthy.work,
        |o| o.rebound.passes = 1,
        |o| o.rebound.work.scanned_ranges = 2,
        |o| o.disabled.interval_ms = Some(1),
        |o| o.names = 15,
        |o| o.bytes -= 1,
        |o| o.answers -= 1,
        |o| o.refusals -= 1,
        |o| o.malformed -= 1,
        |o| o.route_bytes = 0,
        |o| o.record_bytes = 0,
        |o| o.directory_bytes = 0,
        |o| o.external_bytes -= 1,
    ];
    for (index, breakage) in broken.iter().enumerate() {
        let mut tampered = observation.clone();
        breakage(&mut tampered);
        assert!(
            validate(true, Some(tampered)).is_err(),
            "tampered field {index} was accepted"
        );
    }
    assert!(validate(false, Some(observation.clone())).is_err());
    validate(false, None).expect("an absent observation needs a failed audit");
}

#[test]
fn a_recorded_observation_needs_every_scrub_check() {
    let observation = fixture();
    assert!(
        validate_recorded(|id| id == "scrub.audit", Some(observation.clone())).is_err(),
        "one passing audit was enough for a whole scrub inventory"
    );
    validate_recorded(|_| true, Some(observation.clone())).expect("recorded evidence");
    assert!(validate_recorded(|_| true, None).is_err());
    assert!(validate_recorded(|id| id != "scrub.audit", Some(observation)).is_err());
}

#[test]
fn the_documented_phases_are_the_six_labels() {
    for (phase, label) in [
        (Phase::Disabled, "disabled"),
        (Phase::Idle, "idle"),
        (Phase::Scanning, "scanning"),
        (Phase::Waiting, "waiting"),
        (Phase::Returning, "returning"),
        (Phase::Complete, "complete"),
    ] {
        assert_eq!(serde_json::to_value(phase).unwrap(), json!(label));
    }
}
