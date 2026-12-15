use super::*;
use serde_json::{Value, json};

fn status() -> Value {
    json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12,
        "external_through": 12,
        "external_ranges": 4,
        "through": 12,
        "ranges": 4,
        "proof_bytes": 592,
        "mode": "frame",
        "pending": false,
        "built_ranges": 4,
        "built_transactions": 12,
        "backfill_bytes": 2048,
        "prepare_us": 5,
        "writer_us": 40,
        "max_writer_us": 40,
        "frame_reads": 2,
        "frame_bytes": 80,
        "whole_reads": 1,
        "whole_bytes": 2048
    })
}

fn parsed(value: Value) -> Status {
    Status::parse(value).expect("status")
}

#[test]
fn the_documented_status_satisfies_every_invariant() {
    let filled = parsed(status());
    filled.check().expect("valid frame accounting");
    assert_eq!(filled.durable().proof_bytes, 592);
    let partial = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4,
        "through": 3, "ranges": 1, "proof_bytes": 148, "mode": "frame",
        "pending": true, "built_ranges": 1, "built_transactions": 3,
        "backfill_bytes": 2048, "prepare_us": 2, "writer_us": 4, "max_writer_us": 4,
        "frame_reads": 0, "frame_bytes": 0, "whole_reads": 1, "whole_bytes": 2048
    });
    assert!(parsed(partial).pending);
    let whole = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4,
        "through": 0, "ranges": 0, "proof_bytes": 0, "mode": "whole",
        "pending": false, "built_ranges": 0, "built_transactions": 0,
        "backfill_bytes": 0, "prepare_us": 0, "writer_us": 0, "max_writer_us": 0,
        "frame_reads": 0, "frame_bytes": 0, "whole_reads": 12, "whole_bytes": 24576
    });
    parsed(whole).check().expect("unchanged whole control");
    let unbound = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 0, "external_ranges": 0,
        "through": 0, "ranges": 0, "proof_bytes": 0, "mode": "whole",
        "pending": false, "built_ranges": 0, "built_transactions": 0,
        "backfill_bytes": 0, "prepare_us": 0, "writer_us": 0, "max_writer_us": 0,
        "frame_reads": 0, "frame_bytes": 0, "whole_reads": 0, "whole_bytes": 0
    });
    parsed(unbound).check().expect("local store zero counts");
    // A whole bind on an already proof-indexed store keeps its durable prefix.
    let indexed_control = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4,
        "through": 12, "ranges": 4, "proof_bytes": 592, "mode": "whole",
        "pending": false, "built_ranges": 0, "built_transactions": 0,
        "backfill_bytes": 0, "prepare_us": 0, "writer_us": 0, "max_writer_us": 0,
        "frame_reads": 0, "frame_bytes": 0, "whole_reads": 2, "whole_bytes": 4096
    });
    parsed(indexed_control)
        .check()
        .expect("the whole control may report an existing proof index");
}

#[test]
fn auto_reads_may_use_frames_without_durable_coverage() {
    let base = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4,
        "through": 0, "ranges": 0, "proof_bytes": 0, "mode": "auto",
        "pending": false, "built_ranges": 0, "built_transactions": 0,
        "backfill_bytes": 0, "prepare_us": 0, "writer_us": 0, "max_writer_us": 0,
        "frame_reads": 2, "frame_bytes": 80, "whole_reads": 1, "whole_bytes": 2048
    });
    parsed(base.clone()).check().expect("auto cache reads");
    for (field, value) in [
        ("external_through", json!(0)),
        ("external_ranges", json!(0)),
        ("pending", json!(true)),
        ("built_ranges", json!(1)),
        ("built_transactions", json!(3)),
        ("backfill_bytes", json!(2048)),
        ("prepare_us", json!(1)),
    ] {
        let mut forged = base.clone();
        forged[field] = value;
        assert!(
            Status::parse(forged).is_err(),
            "auto forgery on {field} was accepted"
        );
    }
    let mut local = base;
    for (field, value) in [
        ("head", json!(0)),
        ("external_through", json!(0)),
        ("external_ranges", json!(0)),
        ("whole_reads", json!(0)),
        ("whole_bytes", json!(0)),
    ] {
        local[field] = value;
    }
    assert!(Status::parse(local).is_err());
}

#[test]
fn impossible_frame_accounting_is_rejected() {
    let base = status();
    for (field, value) in [
        ("proof_bytes", json!(591)),
        ("through", json!(13)),
        ("ranges", json!(5)),
        ("ranges", json!(3)),
        ("external_through", json!(11)),
        ("mode", json!("mixed")),
        ("mode", Value::Null),
        ("pending", json!(true)),
        ("built_ranges", json!(5)),
        ("built_transactions", json!(2)),
        ("built_ranges", json!(0)),
        ("backfill_bytes", json!(u64::MAX)),
        ("max_writer_us", json!(41)),
    ] {
        let mut forged = base.clone();
        forged[field] = value;
        assert!(
            Status::parse(forged).is_err(),
            "forgery on {field} was accepted"
        );
    }
    let mut extra = status();
    extra["extra"] = json!(1);
    assert!(Status::parse(extra).is_err());
    let mut missing = status();
    missing.as_object_mut().unwrap().remove("whole_bytes");
    assert!(Status::parse(missing).is_err());
}

#[test]
fn the_durable_projection_is_exactly_seven_fields() {
    let value = serde_json::to_value(parsed(status()).durable()).expect("json");
    assert_eq!(value.as_object().unwrap().len(), 7);
    assert!(value.get("mode").is_none());
    assert!(value.get("pending").is_none());
    let mut forged = value;
    forged["mode"] = json!("frame");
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
    edit(&|o| o.external_ranges = 3);
    edit(&|o| o.control_through = 3);
    edit(&|o| o.control_frame_reads = 1);
    edit(&|o| o.control_whole = 0);
    edit(&|o| o.control_matches = 11);
    edit(&|o| o.unbound_reads = 1);
    edit(&|o| o.partial_through = 6);
    edit(&|o| o.partial_built_transactions = 4);
    edit(&|o| o.partial_pending = 0);
    edit(&|o| o.resume_rewinds = 1);
    edit(&|o| o.backfill_ranges = 3);
    edit(&|o| o.backfill_proof_bytes = 591);
    edit(&|o| o.backfill_built_ranges = 2);
    edit(&|o| o.backfill_built_transactions = 8);
    edit(&|o| o.backfill_built_transactions = 12);
    edit(&|o| o.control_read_bytes += 1);
    edit(&|o| o.partial_bytes = u64::MAX);
    edit(&|o| o.covered_frame_bytes = u64::MAX);
    edit(&|o| o.backfill_bytes = 0);
    edit(&|o| o.backfill_frame_reads = 1);
    edit(&|o| o.published_external_through = 18);
    edit(&|o| o.published_ranges = 6);
    edit(&|o| o.published_proof_bytes = 1_035);
    edit(&|o| o.published_built_ranges = 6);
    edit(&|o| o.published_lag = 1);
    edit(&|o| o.published_matches = 20);
    edit(&|o| o.outcome_frame_reads = 2);
    edit(&|o| o.outcome_whole_reads = 1);
    edit(&|o| o.outcome_matches = 0);
    edit(&|o| o.paused_external_through = 3);
    edit(&|o| o.paused_head = 12);
    edit(&|o| o.paused_pending = 1);
    edit(&|o| o.paused_indexed_through = 9);
    edit(&|o| o.paused_covered_frame = 0);
    edit(&|o| o.paused_covered_whole = 1);
    edit(&|o| o.paused_uncovered_whole = 0);
    edit(&|o| o.paused_uncovered_frame = 1);
    edit(&|o| o.paused_files = 3);
    edit(&|o| o.covered_matches = 11);
    edit(&|o| o.covered_whole_reads = 1);
    edit(&|o| o.branch_matches = 0);
    edit(&|o| o.branch_frame_reads = 2);
    edit(&|o| o.branch_whole_reads = 1);
    edit(&|o| o.retry_matches = 0);
    edit(&|o| o.retry_frame_reads = 2);
    edit(&|o| o.retry_whole_reads = 1);
    edit(&|o| o.feed_reads = 3);
    edit(&|o| o.feed_matches = 3);
    edit(&|o| o.feed_frame_reads = 1);
    edit(&|o| o.feed_whole = 0);
    edit(&|o| o.accounting_checks = 2);
    edit(&|o| o.damaged_files = 3);
    edit(&|o| o.missing_open_rejections = 1);
    edit(&|o| o.missing_point_ranges = 1);
    edit(&|o| o.missing_point_ranges = u64::MAX);
    edit(&|o| o.changed_open_rejections = 1);
    edit(&|o| o.changed_point_ranges = 1);
    edit(&|o| o.damaged_points = 5);
    edit(&|o| o.isolated_points = 17);
    edit(&|o| o.interior_ranges = 0);
    edit(&|o| o.narrow_probes = 11);
    edit(&|o| o.narrow_refused = 49);
    edit(&|o| o.narrow_refused = 0);
    edit(&|o| o.audit_rejections = 4);
    edit(&|o| o.intact_points = 11);
    edit(&|o| o.intact_matches = 11);
    edit(&|o| o.portable_file_bytes = 0);
    edit(&|o| o.restored_head = 13);
    edit(&|o| o.restored_through = 3);
    edit(&|o| o.restored_reads = 1);
    edit(&|o| o.restored_matches = 11);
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

#[test]
fn proof_size_is_the_documented_linear_price() {
    assert_eq!(proof_bytes(0, 0), Some(0));
    assert_eq!(proof_bytes(1, 3), Some(148));
    assert_eq!(proof_bytes(4, 12), Some(592));
    assert_eq!(proof_bytes(7, 21), Some(1_036));
    assert_eq!(proof_bytes(u64::MAX, 1), None);
}
