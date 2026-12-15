use super::*;
use serde_json::{Value, json};

fn status() -> Value {
    json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "mode": "auto",
        "budget_bytes": 300,
        "protected_limit": 225,
        "entry_limit": 8192,
        "resident_ranges": 1,
        "resident_bytes": 224,
        "protected_ranges": 1,
        "protected_bytes": 224,
        "hits": 2,
        "misses": 1,
        "admissions": 1,
        "evictions": 0,
        "promotions": 1,
        "demotions": 0,
        "oversized": 0,
        "singletons": 0,
        "races": 0,
        "saved_bytes": 100,
        "build_us": 12
    })
}

fn parsed(value: Value) -> Status {
    Status::parse(value).expect("status")
}

#[test]
fn the_documented_auto_reply_satisfies_every_invariant() {
    parsed(status()).check().expect("valid cache accounting");
    let cold = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "mode": "auto", "budget_bytes": 300, "protected_limit": 225,
        "entry_limit": 8192, "resident_ranges": 0, "resident_bytes": 0,
        "protected_ranges": 0, "protected_bytes": 0, "hits": 0, "misses": 0,
        "admissions": 0, "evictions": 0, "promotions": 0, "demotions": 0,
        "oversized": 0, "singletons": 0, "races": 0, "saved_bytes": 0,
        "build_us": 0
    });
    parsed(cold).check().expect("cold cache");
    let bypass = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "mode": "auto", "budget_bytes": 300, "protected_limit": 225,
        "entry_limit": 8192, "resident_ranges": 0, "resident_bytes": 0,
        "protected_ranges": 0, "protected_bytes": 0, "hits": 0, "misses": 2,
        "admissions": 0, "evictions": 0, "promotions": 0, "demotions": 0,
        "oversized": 1, "singletons": 1, "races": 0, "saved_bytes": 0,
        "build_us": 0
    });
    parsed(bypass)
        .check()
        .expect("one oversized and one singleton");
}

#[test]
fn whole_and_frame_reports_carry_no_cache_state() {
    for mode in ["whole", "frame"] {
        parsed(json!({
            "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
            "mode": mode, "budget_bytes": 0, "protected_limit": 0,
            "entry_limit": 0, "resident_ranges": 0, "resident_bytes": 0,
            "protected_ranges": 0, "protected_bytes": 0, "hits": 0, "misses": 0,
            "admissions": 0, "evictions": 0, "promotions": 0, "demotions": 0,
            "oversized": 0, "singletons": 0, "races": 0, "saved_bytes": 0,
            "build_us": 0
        }))
        .check()
        .expect("zero cache state");
    }
    let mut extra = status();
    extra["extra"] = json!(1);
    assert!(Status::parse(extra).is_err());
    let mut missing = status();
    missing.as_object_mut().unwrap().remove("saved_bytes");
    assert!(Status::parse(missing).is_err());
}

#[test]
fn impossible_cache_accounting_is_rejected() {
    let base = status();
    for (field, value) in [
        ("mode", json!("mixed")),
        ("budget_bytes", json!(0)),
        ("budget_bytes", json!(16_777_217)),
        ("protected_limit", json!(224)),
        ("entry_limit", json!(0)),
        ("resident_ranges", json!(2)),
        ("resident_bytes", json!(301)),
        ("resident_bytes", json!(u64::MAX)),
        ("resident_ranges", json!(u64::MAX)),
        ("protected_ranges", json!(2)),
        ("protected_bytes", json!(226)),
        ("protected_bytes", json!(0)),
        ("misses", json!(2)),
        ("admissions", json!(u64::MAX)),
        ("misses", json!(u64::MAX)),
        ("hits", json!(0)),
        ("saved_bytes", json!(0)),
        ("promotions", json!(3)),
        ("demotions", json!(1)),
        ("resident_bytes", json!(225)),
        ("protected_ranges", json!(0)),
        ("races", json!(1)),
    ] {
        let mut forged = base.clone();
        forged[field] = value;
        assert!(
            Status::parse(forged).is_err(),
            "forgery on {field} was accepted"
        );
    }
    for bytes in [152, 189, 223] {
        let mut forged = base.clone();
        forged["resident_bytes"] = json!(bytes);
        forged["protected_bytes"] = json!(bytes);
        assert!(Status::parse(forged).is_err());
    }
    for mode in ["whole", "frame"] {
        let mut forged = base.clone();
        forged["mode"] = json!(mode);
        assert!(Status::parse(forged).is_err(), "{mode} kept cache state");
    }
}

#[test]
fn the_entry_and_protected_prices_are_documented() {
    assert_eq!(entry_bytes(1), Some(152));
    assert_eq!(entry_bytes(3), Some(224));
    assert_eq!(entry_bytes(16), Some(692));
    assert_eq!(entry_bytes(256), Some(9_332));
    assert_eq!(entry_bytes(u64::MAX), None);
    assert_eq!(protected_limit(7), 5);
    assert_eq!(protected_limit(6), 4);
    assert_eq!(protected_limit(300), 225);
    assert_eq!(protected_limit(448), 336);
    assert_eq!(protected_limit(1_048_576), 786_432);
    assert_eq!(
        protected_limit(u64::MAX),
        u64::MAX / 4 * 3 + (u64::MAX % 4) * 3 / 4
    );
    assert!(protected_limit(u64::MAX) <= u64::MAX / 4 * 3 + 2);
    assert_eq!(entry_bytes(3).and_then(|e| e.checked_mul(2)), Some(448));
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
    edit(&|o| o.rows = 6);
    edit(&|o| o.budget_bytes = 448);
    edit(&|o| o.protected_limit = 336);
    edit(&|o| o.entry_limit = 8_191);
    edit(&|o| o.cold_misses = 2);
    edit(&|o| o.cold_admissions = 0);
    edit(&|o| o.cold_whole_bytes = 0);
    edit(&|o| o.cold_whole_bytes = u64::MAX);
    edit(&|o| o.hits = 1);
    edit(&|o| o.hit_frame_bytes = 0);
    edit(&|o| o.hit_frame_bytes = u64::MAX - 1);
    edit(&|o| {
        o.hit_frame_bytes = o.cold_whole_bytes * 2;
        o.saved_bytes = 0;
    });
    edit(&|o| o.saved_bytes = 1_791);
    edit(&|o| o.saved_bytes = u64::MAX);
    edit(&|o| o.evictions = 1);
    edit(&|o| o.promotions = 2);
    edit(&|o| o.demotions = 2);
    edit(&|o| o.resident_ranges = 2);
    edit(&|o| o.resident_bytes = 225);
    edit(&|o| o.protected_ranges = 1);
    edit(&|o| o.protected_bytes = 224);
    edit(&|o| o.oversized = 0);
    edit(&|o| o.singletons = 0);
    edit(&|o| o.races = 1);
    edit(&|o| o.isolation_reads = 3);
    edit(&|o| o.isolation_events = 1);
    edit(&|o| o.restart_misses = 0);
    edit(&|o| o.restart_hits = 1);
    edit(&|o| o.durable_unchanged = 0);
    edit(&|o| o.durable_proof_bytes = 591);
    edit(&|o| o.durable_hits = 1);
    edit(&|o| o.durable_misses = 1);
    edit(&|o| o.damaged_refusals = 0);
    edit(&|o| o.fenced = 0);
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
