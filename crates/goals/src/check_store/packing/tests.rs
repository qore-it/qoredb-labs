//! Strict validator cases: every counter, the offline reply and untrusted extremes.

use super::*;
use crate::bench_server::protocol::{
    FRAME_PACKING_ADAPTIVE, FRAME_PACKING_INDEPENDENT, FRAME_PACKING_PLANNED,
    FRAME_PACKING_TEMPORAL,
};

fn status(mode: &str) -> Status {
    Status {
        store_id: [7; 16],
        head: HEAD,
        through: HEAD,
        mode: mode.into(),
        packed_layout: true,
        batches: RANGES,
        transactions: HEAD,
        independent: if mode == FRAME_PACKING_INDEPENDENT {
            HEAD
        } else {
            TEMPORAL_FRAMES
        },
        temporal: if mode == FRAME_PACKING_INDEPENDENT {
            0
        } else {
            TEMPORAL_RECORDS
        },
        unchanged: 0,
        input_bytes: 25_964,
        output_bytes: 13_306,
        saved_bytes: 12_658,
        anchor_bytes: if mode == FRAME_PACKING_INDEPENDENT {
            0
        } else {
            9_584
        },
    }
}

#[test]
fn the_recorded_shape_passes_and_each_charge_is_checked() {
    validate(true, Some(fixture())).expect("valid observation");
    assert!(validate(true, None).is_err());
    validate(false, None).expect("a failed run needs no evidence");
    status(FRAME_PACKING_TEMPORAL)
        .active(FRAME_PACKING_TEMPORAL)
        .unwrap();
    assert!(status(FRAME_PACKING_TEMPORAL).off().is_err());
    let base = fixture();
    let mut cases: Vec<Observation> = Vec::new();
    let mut edit = |change: &dyn Fn(&mut Observation)| {
        let mut value = base;
        change(&mut value);
        cases.push(value);
    };
    edit(&|o| o.rows = 3);
    edit(&|o| o.head += 1);
    edit(&|o| o.through -= 1);
    edit(&|o| o.ranges = 1);
    edit(&|o| o.control_frames -= 1);
    edit(&|o| o.independent_frames += 1);
    edit(&|o| o.temporal_frames -= 1);
    edit(&|o| o.temporal_records += 1);
    edit(&|o| o.unchanged = 1);
    edit(&|o| o.batches = 1);
    edit(&|o| o.control_stored = o.independent_stored);
    edit(&|o| o.independent_stored = o.temporal_stored);
    edit(&|o| o.independent_output += 1);
    edit(&|o| o.temporal_output -= 1);
    edit(&|o| o.independent_input -= 1);
    edit(&|o| o.temporal_input += 1);
    edit(&|o| o.anchor_bytes -= 1);
    edit(&|o| {
        o.anchor_bytes = 0;
        o.anchor_stored = 0;
    });
    edit(&|o| o.anchor_spans = 0);
    edit(&|o| o.anchor_spans = 3);
    edit(&|o| {
        o.anchor_bytes += 1;
        o.anchor_stored += 1;
    });
    edit(&|o| o.dependent_read_bytes += 1);
    edit(&|o| o.independent_lengths[3] = u64::MAX);
    edit(&|o| o.temporal_lengths.swap(1, 3));
    edit(&|o| {
        o.control_stored += 1;
        o.temporal_input += 1;
        o.independent_input += 1;
    });
    edit(&|o| o.answers -= 1);
    edit(&|o| o.independent_answers -= 1);
    edit(&|o| o.temporal_answers -= 1);
    edit(&|o| o.replay_checks -= 1);
    edit(&|o| o.reopened_batches = 1);
    edit(&|o| o.reopened_records = 1);
    edit(&|o| o.reopened_stored += 1);
    edit(&|o| o.disabled_stored += 1);
    edit(&|o| o.disabled_layout = false);
    edit(&|o| o.restored_stored -= 1);
    edit(&|o| o.restored_layout = false);
    edit(&|o| o.refusals = 2);
    edit(&|o| {
        o.anchor_stored = u64::MAX;
        o.anchor_bytes = u64::MAX;
        o.temporal_records = u64::MAX;
    });
    assert!(validate_recorded(|id| id != "packing.winners", Some(base)).is_err());
    for (index, case) in cases.iter().enumerate() {
        assert!(
            validate(true, Some(*case)).is_err(),
            "forgery {index} was accepted"
        );
    }
}

#[test]
fn offline_and_active_replies_reject_every_inconsistent_counter() {
    status(FRAME_PACKING_TEMPORAL).check().unwrap();
    status(FRAME_PACKING_INDEPENDENT)
        .active(FRAME_PACKING_INDEPENDENT)
        .unwrap();
    let off = Status {
        mode: FRAME_PACKING_OFF.into(),
        packed_layout: false,
        batches: 0,
        transactions: 0,
        independent: 0,
        temporal: 0,
        unchanged: 0,
        input_bytes: 0,
        output_bytes: 0,
        saved_bytes: 0,
        anchor_bytes: 0,
        ..status(FRAME_PACKING_TEMPORAL)
    };
    off.check().unwrap();
    off.off().unwrap();
    let mut idle = status(FRAME_PACKING_TEMPORAL);
    idle.batches = 0;
    idle.transactions = 0;
    idle.independent = 0;
    idle.temporal = 0;
    idle.input_bytes = 0;
    idle.output_bytes = 0;
    idle.saved_bytes = 0;
    idle.anchor_bytes = 0;
    idle.check().unwrap();
    assert!(idle.off().is_err());

    let mut planned = status(FRAME_PACKING_TEMPORAL);
    planned.mode = FRAME_PACKING_PLANNED.into();
    planned.check().unwrap();
    let mut adaptive = status(FRAME_PACKING_TEMPORAL);
    adaptive.mode = FRAME_PACKING_ADAPTIVE.into();
    adaptive.check().unwrap();
    let mut cases: Vec<Status> = Vec::new();
    let mut edit = |change: &dyn Fn(&mut Status)| {
        let mut value = status(FRAME_PACKING_TEMPORAL);
        change(&mut value);
        cases.push(value);
    };
    edit(&|s| s.mode = "wide".into());
    edit(&|s| s.mode = FRAME_PACKING_INDEPENDENT.into());
    edit(&|s| s.through = HEAD + 1);
    edit(&|s| s.batches = HEAD + 1);
    edit(&|s| s.unchanged = 1);
    edit(&|s| s.transactions -= 1);
    edit(&|s| s.independent -= 1);
    edit(&|s| s.output_bytes += 1);
    edit(&|s| s.input_bytes -= 1);
    edit(&|s| s.saved_bytes -= 1);
    edit(&|s| s.anchor_bytes = 0);
    edit(&|s| s.temporal = 0);
    edit(&|s| s.packed_layout = false);
    edit(&|s| {
        s.independent = u64::MAX;
        s.temporal = u64::MAX;
    });
    edit(&|s| {
        s.temporal = u64::MAX;
        s.anchor_bytes = u64::MAX;
    });
    let disabled = Status {
        mode: FRAME_PACKING_OFF.into(),
        packed_layout: false,
        batches: RANGES,
        ..status(FRAME_PACKING_TEMPORAL)
    };
    cases.push(disabled);
    for (index, case) in cases.iter().enumerate() {
        assert!(case.check().is_err(), "forgery {index} was accepted");
    }
    assert!(status(FRAME_PACKING_OFF).off().is_err());
    assert_eq!(parse_shapes().len(), 5);
    for value in parse_shapes() {
        assert!(Status::parse(value).is_err());
    }
    let good = serde_json::to_value(status(FRAME_PACKING_TEMPORAL)).unwrap();
    Status::parse(good).unwrap();
}

fn parse_shapes() -> Vec<serde_json::Value> {
    let good = serde_json::to_value(status(FRAME_PACKING_TEMPORAL)).unwrap();
    let mut extra = good.clone();
    extra["docs"] = serde_json::json!(1);
    let mut missing = good.clone();
    missing.as_object_mut().unwrap().remove("anchor_bytes");
    let mut text = good.clone();
    text["mode"] = serde_json::json!(1);
    // Untrusted extremes must be refused without an arithmetic panic.
    let mut huge = good;
    huge["head"] = serde_json::json!(u64::MAX);
    huge["through"] = serde_json::json!(u64::MAX);
    huge["transactions"] = serde_json::json!(u64::MAX);
    huge["unchanged"] = serde_json::json!(u64::MAX);
    huge["input_bytes"] = serde_json::json!(u64::MAX);
    vec![extra, missing, text, huge, serde_json::json!([])]
}
