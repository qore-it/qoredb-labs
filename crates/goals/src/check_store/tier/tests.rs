use super::*;
use serde_json::{Value, json};

fn status() -> Value {
    json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 15,
        "sealed_through": 12,
        "sealed_partitions": 4,
        "through": 3,
        "partitions": 1,
        "frame_bytes": 1200,
        "directory_bytes": 92,
        "file_bytes": 1292,
        "locator_bytes": 76,
        "options": {"interval_ms": 60000, "paused": false},
        "pending": true,
        "moves": 1,
        "moved_transactions": 3,
        "written_bytes": 1292,
        "reused_bytes": 0,
        "object_reads":2,"object_read_bytes":2584,
        "prepare_us": 5,
        "writer_us": 40,
        "max_writer_us": 40
    })
}

fn status_json() -> Value {
    status()
}

fn parsed(value: Value) -> Status {
    serde_json::from_value(value).expect("status")
}

#[test]
fn the_documented_status_satisfies_every_invariant() {
    let status = parsed(status());
    status.check().expect("valid status");
    status.durable().check().expect("valid durable projection");
    let idle = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "sealed_through": 12, "sealed_partitions": 4,
        "through": 0, "partitions": 0, "frame_bytes": 0,
        "directory_bytes": 0, "file_bytes": 0, "locator_bytes": 0,
        "options": null, "pending": false, "moves": 0,
        "moved_transactions": 0, "written_bytes": 0, "reused_bytes": 0,
        "object_reads":0,"object_read_bytes":0,
        "prepare_us": 0, "writer_us": 0, "max_writer_us": 0
    });
    parsed(idle.clone()).check().expect("no movement yet");
    parsed(idle)
        .durable()
        .check()
        .expect("local durable projection");
}

#[test]
fn impossible_counters_are_rejected() {
    let base = status();
    for (field, value) in [
        ("through", json!(13)),
        ("sealed_through", json!(16)),
        ("partitions", json!(5)),
        ("partitions", json!(2)),
        ("directory_bytes", json!(88)),
        ("frame_bytes", json!(0)),
        ("file_bytes", json!(1291)),
        ("locator_bytes", json!(75)),
        ("pending", json!(false)),
        ("options", json!({"interval_ms": 0, "paused": false})),
        ("options", json!({"interval_ms": 60000, "paused": true})),
        ("moves", json!(0)),
        ("moves", json!(2)),
        ("moved_transactions", json!(4)),
        ("written_bytes", json!(0)),
        ("written_bytes", json!(1293)),
        ("reused_bytes", json!(1)),
        ("object_reads", json!(0)),
        ("object_read_bytes", json!(2585)),
        ("max_writer_us", json!(41)),
        ("writer_us", json!(100)),
    ] {
        let mut forged = base.clone();
        forged[field] = value;
        assert!(
            parsed(forged).check().is_err(),
            "forgery on {field} was accepted"
        );
    }
    let mut missing = base;
    missing.as_object_mut().unwrap().remove("options");
    assert!(Status::parse(missing).is_err());
    let mut extra = status_json();
    extra["extra"] = json!(1);
    assert!(Status::parse(extra).is_err());
}

#[test]
fn the_durable_projection_is_exactly_ten_fields() {
    let durable = parsed(status()).durable();
    let value = serde_json::to_value(durable).expect("json");
    assert_eq!(value.as_object().unwrap().len(), 10);
    assert!(value.get("moves").is_none());
    let mut forged = value;
    forged["moves"] = json!(1);
    assert!(serde_json::from_value::<Durable>(forged).is_err());
}

#[test]
fn the_recorded_observation_passes_and_rejects_forgeries() {
    validate(true, Some(fixture())).expect("valid observation");
    assert!(matches!(validate(true, None), Err(GoalError::Invalid(_))));
    validate(false, None).expect("a failed run needs no evidence");
    let base = fixture();
    let mut cases: Vec<Observation> = Vec::new();
    let mut edit = |change: &dyn Fn(&mut Observation)| {
        let mut value = base;
        change(&mut value);
        cases.push(value);
    };
    edit(&|o| o.rows = 0);
    edit(&|o| o.parked_ms = FAST_MS);
    edit(&|o| o.sealed_through += 1);
    edit(&|o| o.sealed_partitions = 3);
    edit(&|o| o.first_through = 6);
    edit(&|o| o.parked_head = SEALED);
    edit(&|o| o.parked_moves = 2);
    edit(&|o| o.parked_moved_transactions = 1);
    edit(&|o| o.parked_frame_bytes = 0);
    edit(&|o| o.parked_directory_bytes = 88);
    edit(&|o| o.parked_file_bytes += 1);
    edit(&|o| o.parked_locator_bytes = 152);
    edit(&|o| o.parked_written_bytes = 1);
    edit(&|o| o.parked_reused_bytes = 1);
    edit(&|o| o.parked_object_reads = 1);
    edit(&|o| o.parked_object_read_bytes -= 1);
    edit(&|o| o.max_writer_us = 0);
    edit(&|o| o.max_writer_us = o.writer_us + 1);
    edit(&|o| o.resumed_head += 1);
    edit(&|o| o.resumed_through -= 1);
    edit(&|o| o.resumed_moves = 4);
    edit(&|o| o.resumed_moved_transactions = 12);
    edit(&|o| o.resumed_frame_bytes = o.parked_frame_bytes);
    edit(&|o| o.resumed_directory_bytes = 0);
    edit(&|o| o.resumed_file_bytes += 1);
    edit(&|o| o.resumed_written_bytes = o.resumed_file_bytes);
    edit(&|o| o.resumed_reused_bytes = 1);
    edit(&|o| o.resumed_locator_bytes = 0);
    edit(&|o| o.restored_through = 3);
    edit(&|o| o.restored_sealed_through = 0);
    edit(&|o| o.paused_through = 3);
    edit(&|o| o.paused_head += 1);
    edit(&|o| o.external_files = 3);
    edit(&|o| o.external_bytes -= 1);
    edit(&|o| o.tier_file_bytes = 0);
    edit(&|o| o.base_file_bytes = 0);
    edit(&|o| o.portable_file_bytes = 0);
    edit(&|o| o.missing_rejections = 3);
    edit(&|o| o.corrupt_rejections = 1);
    edit(&|o| o.binding_rejections = 3);
    edit(&|o| o.fallback_rejections = 2);
    for (index, case) in cases.iter().enumerate() {
        assert!(
            matches!(validate(true, Some(*case)), Err(GoalError::Invalid(_))),
            "forgery {index} was accepted"
        );
    }
    assert!(matches!(
        validate(false, Some(base)),
        Err(GoalError::Invalid(_))
    ));
}
