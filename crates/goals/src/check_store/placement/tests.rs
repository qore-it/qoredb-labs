use super::model::{BUCKETS, GROUPS, MEMBERS, bit, buckets, slot};
use super::*;
use crate::check_store::tier_code;

fn broken(change: impl Fn(&mut Observation)) -> Result<(), GoalError> {
    let mut observation = super::fixture();
    change(&mut observation);
    validate(true, Some(observation))
}

#[test]
fn the_recorded_fixture_is_accepted_and_must_exist_for_a_passed_audit() {
    let observation = super::fixture();
    validate(true, Some(observation.clone())).unwrap();
    validate(false, None).unwrap();
    assert!(validate(false, Some(observation.clone())).is_err());
    assert!(validate(true, None).is_err());
    assert_eq!(observation.objects.len(), 16);
    assert!(!observation.control.durable);
    assert!(observation.cycle.durable && observation.balanced.durable);
    assert_eq!(observation.cycle.marker_bytes, MARKER_BYTES);
    assert_eq!(observation.control.bucket_bytes, [0; BUCKETS]);
}

#[test]
fn the_control_keeps_the_digest_slots_but_reports_no_marker_loads() {
    let objects = super::fixture().objects;
    // The physical control routes every role by the whole digest.
    let placed = model::layout(Policy::Digest, &objects).unwrap();
    let mut slots = [0u64; MEMBERS];
    for object in &objects {
        for role in 0..tier_code::ROLES {
            let slot = tier_code::role_slot(&object.digest, role);
            slots[usize::from(slot)] += object.piece();
        }
    }
    assert_eq!(placed.slot_bytes, slots);
    assert_eq!(placed.bucket_bytes, [0; BUCKETS]);
    assert_eq!(
        placed.slot_bytes.iter().sum::<u64>(),
        4 * model::halves(&objects).unwrap()
    );
    // The reported control carries no placement marker, so no load at all.
    let control = expected(Policy::Digest, [0x5a; 16], RANGES, &objects, false).unwrap();
    assert!(!control.durable && control.marker_bytes == 0);
    assert_eq!(control.bucket_bytes, [0; BUCKETS]);
    assert_eq!(control.slot_bytes, [0; MEMBERS]);
    assert_eq!(control.peak_link_bytes, 0);
    assert_eq!(control.odd_ranges, 0);
    assert_eq!(
        control.external_bytes,
        objects.iter().map(|object| object.length).sum::<u64>()
    );
}

#[test]
fn the_cycle_is_the_range_ordinal_and_every_link_sees_two_rows() {
    let objects = super::fixture().objects;
    let placed = model::layout(Policy::Cycle, &objects).unwrap();
    let rows = buckets(Policy::Cycle, &objects).unwrap().unwrap();
    assert_eq!(rows.len(), objects.len());
    assert_eq!(rows, (0..16).map(|i| (i % 8) as u8).collect::<Vec<_>>());
    let mut expected = [0u64; BUCKETS];
    for (object, row) in objects.iter().zip(&rows) {
        expected[usize::from(*row)] += object.piece();
    }
    assert_eq!(placed.bucket_bytes, expected);
    // Any two groups see each slot pair exactly twice in the eight rows.
    for from_group in 0..GROUPS {
        for to_group in 0..GROUPS {
            if from_group == to_group {
                continue;
            }
            for from in 0..=2 * from_group as u8 + 1 {
                for to in 0..=2 * to_group as u8 + 1 {
                    if from / 2 != from_group as u8 || to / 2 != to_group as u8 {
                        continue;
                    }
                    let seen = (0..BUCKETS as u8)
                        .filter(|bucket| model::link_rows(*bucket, from_group, to_group, from, to))
                        .count();
                    assert_eq!(seen, 2, "groups {from_group}->{to_group} {from}->{to}");
                }
            }
        }
    }
    // Each bucket row has one slot per group, so the bits fix the vectors.
    for bucket in 0..BUCKETS as u8 {
        let vector: Vec<u8> = (0..GROUPS).map(|group| slot(bucket, group)).collect();
        let expected: Vec<u8> = (0..GROUPS)
            .map(|group| 2 * group as u8 + bit(bucket, group))
            .collect();
        assert_eq!(vector, expected, "bucket {bucket}");
    }
    let widest = placed.slot_bytes.iter().copied().max().unwrap();
    assert!(placed.peak_link_bytes <= widest && placed.peak_link_bytes > 0);
}

#[test]
fn the_balanced_rows_are_least_loaded_and_lowest_on_ties() {
    let objects = super::fixture().objects;
    let rows = buckets(Policy::Balanced, &objects).unwrap().unwrap();
    let mut load = [0u64; BUCKETS];
    for (ordinal, object) in objects.iter().enumerate() {
        let best = (0..BUCKETS)
            .min_by_key(|candidate| (load[*candidate], *candidate))
            .unwrap();
        assert_eq!(usize::from(rows[ordinal]), best, "object {ordinal}");
        load[best] += object.piece();
    }
    let placed = model::layout(Policy::Balanced, &objects).unwrap();
    assert_eq!(placed.bucket_bytes, load);
    let largest = objects.iter().map(Object::piece).max().unwrap();
    assert!(load.iter().max().unwrap() - load.iter().min().unwrap() <= largest);
    assert_eq!(load.iter().sum::<u64>(), model::halves(&objects).unwrap());
}

#[test]
fn the_peak_link_is_the_largest_ordered_repair_over_two_withheld_groups() {
    let objects = super::fixture().objects;
    let placed = model::layout(Policy::Cycle, &objects).unwrap();
    let rows = buckets(Policy::Cycle, &objects).unwrap().unwrap();
    let mut links = [0u64; MEMBERS * MEMBERS];
    // Each ordered pair of the four role slots contributes the row's bytes once.
    for bucket in 0..BUCKETS as u8 {
        let row = placed.bucket_bytes[usize::from(bucket)];
        for from in 0..GROUPS {
            for to in 0..GROUPS {
                if from != to {
                    let a = usize::from(slot(bucket, from));
                    let b = usize::from(slot(bucket, to));
                    links[a * MEMBERS + b] += row;
                }
            }
        }
    }
    assert_eq!(placed.peak_link_bytes, links.iter().copied().max().unwrap());
    // The twelve ordered group pairs each carry one half-share per object.
    assert_eq!(
        links.iter().sum::<u64>(),
        12 * model::halves(&objects).unwrap()
    );
    assert_eq!(rows.len(), objects.len());
    let widest = placed.slot_bytes.iter().copied().max().unwrap();
    assert!(placed.peak_link_bytes <= widest && placed.peak_link_bytes > 0);
}

#[test]
fn the_model_agrees_with_the_public_placement_replay() {
    use crate::bench_server::frame_inventory::placed::Loads;
    let objects = super::fixture().objects;
    for policy in [Policy::Digest, Policy::Cycle, Policy::Balanced] {
        let mut loads = Loads::default();
        let placed = model::layout(policy, &objects).unwrap();
        for (index, object) in objects.iter().enumerate() {
            let name: String = object
                .digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let roles = loads
                .place(policy.label(), &format!("{name}.qpk"), object.length)
                .unwrap();
            let mut roles = roles.to_vec();
            roles.sort_unstable();
            let mut expected: Vec<usize> =
                placed.slots[index].iter().map(|s| *s as usize).collect();
            expected.sort_unstable();
            assert_eq!(roles, expected, "{} object {index}", policy.label());
        }
        assert_eq!(loads.odd, placed.odd);
        assert_eq!(loads.buckets, placed.bucket_bytes);
        assert_eq!(loads.slots, placed.slot_bytes);
        let widest = loads.links.iter().flatten().copied().max().unwrap();
        assert_eq!(widest, placed.peak_link_bytes, "{}", policy.label());
    }
}

#[test]
fn the_fixture_objects_or_store_cannot_change() {
    for change in [
        |o: &mut Observation| o.ranges = 15,
        |o: &mut Observation| o.partial = 12,
        |o: &mut Observation| {
            o.objects.pop();
        },
        |o: &mut Observation| o.objects[0].length += 1,
        |o: &mut Observation| o.objects[4].digest = o.objects[5].digest,
        |o: &mut Observation| o.objects[7].digest[31] ^= 1,
        |o: &mut Observation| o.objects[5].length = u64::MAX,
        |o: &mut Observation| o.available_mask = 255,
        |o: &mut Observation| o.digest_peak_link_bytes = 0,
        |o: &mut Observation| o.control.store_id = [4; 16],
        |o: &mut Observation| o.cycle.store_id = [4; 16],
        |o: &mut Observation| o.answers = 15,
        |o: &mut Observation| o.degraded_answers = 0,
        |o: &mut Observation| o.prefix_answers = 16,
        |o: &mut Observation| o.names = 15,
        |o: &mut Observation| o.statuses = 5,
        |o: &mut Observation| o.refusals = 2,
        |o: &mut Observation| o.conflicts = 0,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn digest_uses_no_odd_counter_and_mapped_totals_do_not_wrap() {
    let f = super::fixture();
    let odd = Reported {
        external_bytes: 11471,
        ..f.control
    };
    odd.check().unwrap();
    let disabled = Reported {
        enabled: false,
        ..odd
    };
    disabled.check().unwrap();
    let huge = Reported {
        bucket_bytes: [u64::MAX; 8],
        external_bytes: u64::MAX,
        odd_ranges: 1,
        ..f.balanced
    };
    assert!(huge.check().is_err());
    let mut changed = f.clone();
    changed.objects[0].length += 2;
    let id = changed.control.store_id;
    let all = &changed.objects;
    changed.control = expected(Policy::Digest, id, RANGES, all, false).unwrap();
    changed.cycle = expected(Policy::Cycle, id, RANGES, all, true).unwrap();
    changed.inherited = changed.cycle;
    changed.balanced = expected(Policy::Balanced, id, RANGES, all, true).unwrap();
    changed.grown = changed.balanced;
    changed.prefix = expected(Policy::Balanced, id, RANGES, &all[..8], true).unwrap();
    changed.digest_peak_link_bytes = derived(Policy::Digest, all).unwrap().peak_link_bytes;
    assert!(validate(true, Some(changed)).is_err());
}

#[test]
fn each_policy_must_report_its_own_slots_rows_and_marker() {
    for change in [
        |o: &mut Observation| o.cycle.mode = Policy::Balanced,
        |o: &mut Observation| o.cycle.durable = false,
        |o: &mut Observation| o.cycle.marker_bytes = 0,
        |o: &mut Observation| o.cycle.bucket_bytes[0] += 1,
        |o: &mut Observation| o.cycle.slot_bytes[1] += 1,
        |o: &mut Observation| o.cycle.peak_link_bytes += 1,
        |o: &mut Observation| o.cycle.odd_ranges += 1,
        |o: &mut Observation| o.balanced.bucket_bytes.swap(0, 1),
        |o: &mut Observation| o.control.durable = true,
        |o: &mut Observation| o.control.marker_bytes = MARKER_BYTES,
        |o: &mut Observation| o.control.bucket_bytes[2] = 1,
        |o: &mut Observation| o.control.slot_bytes[0] ^= 1,
        |o: &mut Observation| o.control.mode = Policy::Cycle,
        |o: &mut Observation| o.inherited.mode = Policy::Digest,
        |o: &mut Observation| o.inherited.durable = false,
        |o: &mut Observation| o.prefix.external_through = 16,
        |o: &mut Observation| o.prefix.external_ranges = 16,
        |o: &mut Observation| o.prefix.bucket_bytes[7] += 1,
        |o: &mut Observation| o.grown.bucket_bytes[3] += 1,
        |o: &mut Observation| o.grown.head = 15,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn a_reply_rejects_missing_extra_or_inconsistent_fields() {
    let value = serde_json::to_value(super::fixture().cycle).unwrap();
    assert!(Reported::parse(value.clone()).is_ok());
    let mut extra = value.as_object().unwrap().clone();
    extra.insert("slots".into(), serde_json::json!(1));
    assert!(Reported::parse(serde_json::Value::Object(extra)).is_err());
    let mut missing = value.as_object().unwrap().clone();
    missing.remove("peak_link_bytes");
    assert!(Reported::parse(serde_json::Value::Object(missing)).is_err());
    for (field, wrong) in [
        ("marker_bytes", serde_json::json!(0)),
        ("durable", serde_json::json!(false)),
        ("odd_ranges", serde_json::json!(0)),
        ("peak_link_bytes", serde_json::json!(u64::MAX)),
        ("enabled", serde_json::json!(false)),
        ("external_ranges", serde_json::json!(0)),
        ("slot_bytes", serde_json::json!([1, 2, 3, 4, 5, 6, 7, 8])),
    ] {
        let mut forged = value.as_object().unwrap().clone();
        forged.insert(field.into(), wrong);
        assert!(
            Reported::parse(serde_json::Value::Object(forged)).is_err(),
            "{field}"
        );
    }
    let mut foreign = super::fixture().cycle;
    foreign.store_id = [9; 16];
    assert!(foreign.bound([4; 16]).is_err());
}

#[test]
fn recorded_evidence_must_agree_with_the_placement_checks() {
    let observation = super::fixture();
    let all = |_id: &str| true;
    validate_recorded(all, Some(observation.clone())).unwrap();
    assert!(validate_recorded(|id| id == "placement.audit", Some(observation.clone())).is_err());
    assert!(validate_recorded(|_| false, Some(observation.clone())).is_err());
    assert!(validate_recorded(all, None).is_err());
    let mut wrong = observation;
    wrong.grown.peak_link_bytes += 1;
    assert!(validate_recorded(all, Some(wrong)).is_err());
}
