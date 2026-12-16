use super::layout::{Layout, Mode, mask_slots};
use super::report::{Mask, Window};
use super::*;
use crate::check_store::placement::{self, Object, Policy, Reported, model, seed};
use qoredb_goals::GoalError;
use serde_json::{Value, json};

fn broken(change: impl Fn(&mut Observation)) -> Result<(), GoalError> {
    let mut observation = super::observation::fixture();
    change(&mut observation);
    validate(true, Some(observation))
}

fn store() -> [u8; 16] {
    [0x5au8; 16]
}

#[test]
fn the_recorded_fixture_is_accepted_and_must_exist_for_a_passed_audit() {
    let observation = super::observation::fixture();
    validate(true, Some(observation.clone())).unwrap();
    validate(false, None).unwrap();
    assert!(validate(false, Some(observation.clone())).is_err());
    assert!(validate(true, None).is_err());
    assert_eq!(observation.objects.len(), 16);
    assert!(observation.online_layout.durable && observation.window_layout.durable);
    assert_eq!(observation.online_layout.marker_bytes, MARKER_BYTES);
    assert_eq!(observation.window_layout.marker_bytes, MARKER_BYTES);
    assert_eq!(observation.cycle.marker_bytes, placement::MARKER_BYTES);
    assert_eq!(observation.online.decisions, RANGES);
    assert_eq!(observation.window.decisions, RANGES);
}

#[test]
fn the_two_horizons_count_one_and_nine_visible_ranges() {
    let o = super::observation::fixture();
    assert!(o.online_widths.iter().all(|width| *width == 1));
    assert_eq!(
        o.window_widths,
        vec![9, 9, 9, 9, 9, 9, 9, 9, 8, 7, 6, 5, 4, 3, 2, 1]
    );
    assert_eq!(o.online.visible_ranges, RANGES);
    assert_eq!(o.window.visible_ranges, 108);
    assert_eq!(o.online.max_visible, 1);
    assert_eq!(o.window.max_visible, 9);
    assert_eq!(o.online.preview_ranges, 0);
    assert_eq!(o.window.preview_ranges, RANGES - 1);
    assert_eq!(o.online.preview_bytes, 0);
    let after_first: u64 = o.objects.iter().skip(1).map(|object| object.length).sum();
    assert_eq!(o.window.preview_bytes, after_first);
    assert_eq!(o.online.max_backlog, RANGES);
    assert_eq!(o.window.max_backlog, RANGES);
    assert_eq!(o.online.last_visible, 1);
    assert_eq!(o.window.last_visible, 1);
    let plan = schedule(Mode::Window, &o.objects).unwrap();
    assert_eq!(
        o.window.last_mask,
        Mask(plan.masks.last().copied().map(u64::from))
    );
    assert_eq!(o.window.edits, plan.edits);
}

#[test]
fn the_observed_widths_or_objects_cannot_change() {
    for change in [
        |o: &mut Observation| o.window_widths[0] = 8,
        |o: &mut Observation| {
            o.online_widths.pop();
        },
        |o: &mut Observation| {
            o.objects.pop();
        },
        |o: &mut Observation| o.objects[3].length += 2,
        |o: &mut Observation| o.objects[6].digest = o.objects[7].digest,
        |o: &mut Observation| o.objects[1].digest[0] ^= 1,
        |o: &mut Observation| o.window.store_id = [4; 16],
        |o: &mut Observation| o.online.store_id = [4; 16],
        |o: &mut Observation| o.window_layout.store_id = [4; 16],
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn the_two_replies_cannot_be_swapped_or_relabelled() {
    for change in [
        |o: &mut Observation| o.online.mode = "window".into(),
        |o: &mut Observation| o.window.mode = "online".into(),
        |o: &mut Observation| o.online.limit = 9,
        |o: &mut Observation| o.window.limit = 1,
        |o: &mut Observation| o.online_layout.mode = Mode::Window,
        |o: &mut Observation| o.window_layout.mode = Mode::Online,
        |o: &mut Observation| o.online = o.window.clone(),
        |o: &mut Observation| o.window_layout = o.online_layout,
        |o: &mut Observation| o.online.decisions = 15,
        |o: &mut Observation| o.window.visible_ranges -= 1,
        |o: &mut Observation| o.window.max_visible = 8,
        |o: &mut Observation| o.window.last_visible = 2,
        |o: &mut Observation| o.online.edits += 1,
        |o: &mut Observation| o.online.last_mask = Mask(Some(15)),
        |o: &mut Observation| o.window.last_mask = Mask(None),
        |o: &mut Observation| o.window.preview_bytes += 1,
        |o: &mut Observation| o.window.preview_ranges = 16,
        |o: &mut Observation| o.online.preview_ranges = 1,
        |o: &mut Observation| o.online.max_planning_us = o.online.planning_us + 1,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn a_wrong_or_missing_mask_charge_is_refused() {
    for change in [
        |o: &mut Observation| o.online_layout.mask_bytes[0] += 1,
        |o: &mut Observation| o.online_layout.mask_bytes.swap(0, 3),
        |o: &mut Observation| o.online_layout.bucket_bytes[0] += 1,
        |o: &mut Observation| o.online_layout.bucket_bytes.swap(1, 2),
        |o: &mut Observation| o.online_layout.slot_bytes[0] += 1,
        |o: &mut Observation| o.online_layout.peak_link_bytes += 1,
        |o: &mut Observation| o.online_layout.odd_ranges += 1,
        |o: &mut Observation| o.online_layout.mask_bytes = [u64::MAX; MASK_ROWS],
        |o: &mut Observation| o.online_layout.bucket_bytes = [u64::MAX; model::BUCKETS],
        |o: &mut Observation| o.online_layout.slot_bytes = [u64::MAX; model::MEMBERS],
        |o: &mut Observation| o.online_layout.external_bytes = u64::MAX,
        |o: &mut Observation| o.online_layout.marker_bytes = placement::MARKER_BYTES,
        |o: &mut Observation| o.online_layout.durable = false,
        |o: &mut Observation| o.window_layout.peak_link_bytes = 0,
        |o: &mut Observation| o.window_layout.slot_bytes = o.online_layout.slot_bytes,
        |o: &mut Observation| o.online_layout.external_through = RANGES + 1,
        |o: &mut Observation| o.online_layout.head = RANGES - 1,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn a_legacy_binding_cannot_report_a_window_or_a_masked_marker() {
    for change in [
        |o: &mut Observation| o.cycle_window.limit = 9,
        |o: &mut Observation| o.cycle_window.mode = "window".into(),
        |o: &mut Observation| o.cycle_window.decisions = 1,
        |o: &mut Observation| o.cycle_window.last_mask = Mask(Some(1)),
        |o: &mut Observation| o.cycle.marker_bytes = MARKER_BYTES,
        |o: &mut Observation| o.cycle.mode = Policy::Balanced,
        |o: &mut Observation| o.cycle.bucket_bytes[0] += 1,
        |o: &mut Observation| o.cycle_window.external_ranges = RANGES - 1,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn every_rebind_must_reset_its_counters() {
    for change in [
        |o: &mut Observation| o.restarted.decisions = 1,
        |o: &mut Observation| o.restarted.last_mask = Mask(Some(0)),
        |o: &mut Observation| o.restarted.planning_us = 1,
        |o: &mut Observation| o.degraded.max_backlog = 1,
        |o: &mut Observation| o.continued.max_backlog = 1,
        |o: &mut Observation| o.continued.limit = 1,
        |o: &mut Observation| o.degraded.visible_ranges = 9,
        |o: &mut Observation| o.degraded.last_visible = 1,
        |o: &mut Observation| o.restarted.external_through = RANGES - 1,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn the_degraded_probe_must_use_the_surviving_pair_and_every_answer() {
    for change in [
        |o: &mut Observation| o.donor_bytes[2] += 1,
        |o: &mut Observation| o.donor_bytes[0] = 0,
        |o: &mut Observation| o.available_mask = 0x3f,
        |o: &mut Observation| o.answers = RANGES - 1,
        |o: &mut Observation| o.recovered_answers = 0,
        |o: &mut Observation| o.recovered_head = RANGES - 1,
        |o: &mut Observation| o.recovered_external_ranges = RANGES,
        |o: &mut Observation| o.online_names = RANGES - 1,
        |o: &mut Observation| o.window_files = 4 * RANGES - 1,
        |o: &mut Observation| o.online_bytes -= 1,
        |o: &mut Observation| o.statuses = 4,
        |o: &mut Observation| o.refusals = 2,
        |o: &mut Observation| o.conflicts = 0,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn a_mask_reply_needs_fourteen_keys_and_a_legacy_reply_thirteen() {
    let fixture = super::observation::fixture();
    let masked = serde_json::to_value(fixture.window_layout).unwrap();
    assert_eq!(masked.as_object().unwrap().len(), FIELDS);
    Layout::parse(masked.clone()).unwrap();
    let legacy = serde_json::to_value(fixture.cycle).unwrap();
    assert_eq!(legacy.as_object().unwrap().len(), LEGACY_FIELDS);
    Reported::parse(legacy.clone()).unwrap();
    assert!(Reported::parse(masked.clone()).is_err());
    assert!(Layout::parse(legacy.clone()).is_err());
    let mut missing = masked.as_object().unwrap().clone();
    missing.remove("mask_bytes");
    assert!(Layout::parse(Value::Object(missing)).is_err());
    let mut extra = masked.as_object().unwrap().clone();
    extra.insert("mask".into(), json!(1));
    assert!(Layout::parse(Value::Object(extra)).is_err());
    let mut short = masked.as_object().unwrap().clone();
    short.insert("mask_bytes".into(), json!([0, 0, 0]));
    assert!(Layout::parse(Value::Object(short)).is_err());
    for (field, wrong) in [
        ("mask_bytes", json!(null)),
        ("bucket_bytes", json!([0])),
        ("mode", json!("digest")),
        ("mode", json!("cycle")),
        ("marker_bytes", json!(0)),
        ("durable", json!(false)),
        ("peak_link_bytes", json!(u64::MAX)),
        ("mask_bytes", Value::Array(vec![json!(u64::MAX); 16])),
    ] {
        let mut forged = masked.as_object().unwrap().clone();
        forged.insert(field.into(), wrong);
        assert!(Layout::parse(Value::Object(forged)).is_err(), "{field}");
    }
}

#[test]
fn a_window_reply_needs_seventeen_keys_and_its_own_horizon() {
    let fixture = super::observation::fixture();
    let value = serde_json::to_value(&fixture.window).unwrap();
    assert_eq!(value.as_object().unwrap().len(), WINDOW_FIELDS);
    Window::parse(value.clone()).unwrap();
    let mut missing = value.as_object().unwrap().clone();
    missing.remove("last_mask");
    assert!(Window::parse(Value::Object(missing)).is_err());
    for (field, wrong) in [
        ("last_mask", json!(16)),
        ("last_mask", json!("seven")),
        ("limit", json!(8)),
        ("mode", json!("wide")),
        ("decisions", json!(0)),
        ("visible_ranges", json!(1)),
        ("preview_ranges", json!(145)),
        ("max_visible", json!(10)),
        ("last_visible", json!(0)),
        ("max_planning_us", json!(u64::MAX)),
        ("max_backlog", json!(0)),
        ("external_through", json!(RANGES + 1)),
        ("head", json!(8)),
    ] {
        let mut forged = value.as_object().unwrap().clone();
        forged.insert(field.into(), wrong);
        assert!(Window::parse(Value::Object(forged)).is_err(), "{field}");
    }
}

#[test]
fn the_mask_row_implies_slots_links_and_the_peak() {
    let fixture = super::observation::fixture();
    let layout = fixture.window_layout;
    let mut slots = [0u64; model::MEMBERS];
    for (mask, total) in layout.mask_bytes.iter().enumerate() {
        for slot in mask_slots(mask as u8) {
            slots[slot] += total;
        }
    }
    assert_eq!(layout.slots().unwrap(), slots);
    assert_eq!(layout.slot_bytes, slots);
    let links = layout.links().unwrap();
    assert_eq!(layout.peak().unwrap(), layout.peak_link_bytes);
    assert_eq!(
        links.iter().flatten().copied().max(),
        Some(layout.peak_link_bytes)
    );
    for (from, row) in links.iter().enumerate() {
        for (to, value) in row.iter().enumerate() {
            assert_eq!(*value, links[to][from], "links are directed pairs");
            if from == to {
                assert_eq!(*value, 0);
            }
        }
    }
    let halves = model::halves(&fixture.objects).unwrap();
    assert_eq!(layout.mask_bytes.iter().sum::<u64>(), halves);
    assert_eq!(
        layout.bucket_bytes,
        super::layout::buckets(&layout.mask_bytes).unwrap()
    );
    assert_eq!(
        layout.bucket_bytes.iter().sum::<u64>(),
        (layout.external_bytes + layout.odd_ranges) / 2
    );
}

#[test]
fn the_schedule_names_every_object_and_its_own_totals() {
    let objects = seed::objects(store()).unwrap();
    for mode in [Mode::Online, Mode::Window] {
        let plan = schedule(mode, &objects).unwrap();
        let (loads, odd) = super::observation::charges(&objects, &plan.masks).unwrap();
        assert_eq!(plan.masks.len(), objects.len());
        assert_eq!(loads, plan.loads);
        assert_eq!(odd, plan.odd);
        let layout = expected_layout(mode, &plan, &objects, store(), true).unwrap();
        assert_eq!(layout.mask_bytes, plan.loads);
        assert_eq!(layout.slot_bytes, plan.slot_bytes);
        assert_eq!(layout.peak_link_bytes, plan.peak);
        assert_eq!(layout.peak().unwrap(), plan.peak);
        assert_eq!(layout.links().unwrap(), plan.links);
        layout.check().unwrap();
    }
    let short = schedule(Mode::Window, &objects[..2]).unwrap();
    assert!(expected_layout(Mode::Window, &short, &objects, store(), true).is_err());
    assert!(expected_window(Mode::Window, &short, &objects, store(), true).is_err());
    assert!(observation::charges(&objects, &[0; 3]).is_err());
}

#[test]
fn the_expected_replies_bind_the_store_head_and_routed_prefix() {
    let objects = seed::objects(store()).unwrap();
    let plan = schedule(Mode::Window, &objects).unwrap();
    let counted = expected_window(Mode::Window, &plan, &objects, store(), true).unwrap();
    counted.bound(store(), RANGES).unwrap();
    assert!(counted.bound([4; 16], RANGES).is_err());
    assert!(counted.bound(store(), RANGES - 1).is_err());
    let reset = expected_window(Mode::Window, &plan, &objects, store(), false).unwrap();
    assert!(!reset.counted() && reset.limit == 9 && reset.external_ranges == RANGES);
    reset.check().unwrap();
    let idle = expected_layout(Mode::Window, &plan, &objects, store(), false).unwrap();
    assert!(!idle.durable && idle.mask_bytes == [0; MASK_ROWS] && idle.marker_bytes == 0);
    idle.check().unwrap();
}

#[test]
fn recorded_evidence_must_agree_with_the_window_checks() {
    let observation = super::observation::fixture();
    let all = |_id: &str| true;
    validate_recorded(all, Some(observation.clone())).unwrap();
    assert!(validate_recorded(|id| id == "window.audit", Some(observation.clone())).is_err());
    assert!(validate_recorded(|_| false, Some(observation.clone())).is_err());
    assert!(validate_recorded(all, None).is_err());
    let mut wrong = observation;
    wrong.window.visible_ranges -= 1;
    assert!(validate_recorded(all, Some(wrong)).is_err());
}

#[test]
fn every_observation_object_survives_a_json_round_trip() {
    let observation = super::observation::fixture();
    let bytes = serde_json::to_vec(&observation).unwrap();
    assert!(bytes.len() < 64 * 1024);
    let back: Observation = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(back, observation);
    let mut extra = serde_json::to_value(&observation).unwrap();
    extra
        .as_object_mut()
        .unwrap()
        .insert("ranges".into(), json!(1));
    assert!(serde_json::from_value::<Observation>(extra).is_err());
    let objects: Vec<Object> = observation.objects.clone();
    assert_eq!(objects, seed::objects(store()).unwrap());
}

#[test]
fn the_observed_planning_times_keep_only_their_own_bounds() {
    let fixture = super::observation::fixture();
    let mut planned = fixture.window.clone();
    planned.planning_us = 31;
    planned.max_planning_us = 9;
    planned.check().unwrap();
    planned.planning_us = 8;
    assert!(planned.check().is_err());
    planned.planning_us = 16 * 9 + 1;
    planned.max_planning_us = 9;
    assert!(planned.check().is_err());
    planned.planning_us = 100;
    planned.max_planning_us = 5;
    assert!(planned.check().is_err());
    planned.planning_us = u64::MAX;
    planned.max_planning_us = u64::MAX;
    planned.check().unwrap();
    let mut counted = fixture.window.clone();
    counted.planning_us = 0;
    counted.max_planning_us = 0;
    counted.check().unwrap();
    assert!(counted.same_counters(&fixture.window));
    counted.visible_ranges += 1;
    assert!(!counted.same_counters(&fixture.window));
}

#[test]
fn a_drained_trickle_or_a_mid_drain_preview_stays_valid() {
    let fixture = super::observation::fixture();
    let trickle = Window {
        max_backlog: 1,
        preview_ranges: 40,
        visible_ranges: 16,
        ..fixture.window.clone()
    };
    trickle.check().unwrap();
    let excessive = Window {
        preview_ranges: 16 * 9 + 1,
        ..trickle.clone()
    };
    assert!(excessive.check().is_err());
    let drained = Window {
        max_backlog: 0,
        ..trickle
    };
    assert!(drained.check().is_err());
}

#[test]
fn a_persisted_probe_needs_the_last_mask_key_and_its_reset_null() {
    let observation = super::observation::fixture();
    let mut value = serde_json::to_value(&observation).unwrap();
    assert!(
        value["restarted"]
            .as_object()
            .unwrap()
            .contains_key("last_mask")
    );
    value["restarted"]
        .as_object_mut()
        .unwrap()
        .remove("last_mask");
    assert!(serde_json::from_value::<Observation>(value).is_err());
    let mut counted = serde_json::to_value(&observation).unwrap();
    counted["window"]
        .as_object_mut()
        .unwrap()
        .insert("last_mask".into(), serde_json::Value::Null);
    let counted: Observation = serde_json::from_value(counted).unwrap();
    assert!(validate(true, Some(counted)).is_err());
    let mut reset = serde_json::to_value(&observation).unwrap();
    reset["restarted"]
        .as_object_mut()
        .unwrap()
        .insert("last_mask".into(), json!(3));
    let reset: Observation = serde_json::from_value(reset).unwrap();
    assert!(validate(true, Some(reset)).is_err());
}
