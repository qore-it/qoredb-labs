use super::observation::{fixture, page};
use super::*;
use crate::check_store::tier::{FIRST, ROWS, SEALED, SEALED_RANGES};
use serde_json::{Value, json};

fn mirror() -> Value {
    json!({"interval_ms": 1000, "max_bytes": 18446744073709551615u64})
}

fn status() -> Value {
    json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12,
        "external_through": 12,
        "external_ranges": 4,
        "external_bytes": 4800,
        "options": mirror(),
        "through": 12,
        "ranges": 4,
        "bytes": 4800,
        "passes": 1,
        "pending": false,
        "limited": false,
        "checked_ranges": 4,
        "primary_read_bytes": 4800,
        "mirror_read_bytes": 4800,
        "written_bytes": 4800,
        "created": 4,
        "repaired_primary": 0,
        "repaired_mirror": 0,
        "work_us": 40,
        "max_work_us": 10
    })
}

fn parsed(value: Value) -> Status {
    Status::parse(value).expect("status")
}

#[test]
fn the_documented_status_satisfies_every_invariant() {
    parsed(status()).check().expect("complete protection");
    let disabled = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4, "external_bytes": 4800,
        "options": null, "through": 0, "ranges": 0, "bytes": 0, "passes": 0,
        "pending": false, "limited": false, "checked_ranges": 0,
        "primary_read_bytes": 0, "mirror_read_bytes": 0, "written_bytes": 0,
        "created": 0, "repaired_primary": 0, "repaired_mirror": 0,
        "work_us": 0, "max_work_us": 0
    });
    parsed(disabled).check().expect("disabled mirror");
    let partial = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4, "external_bytes": 4800,
        "options": {"interval_ms": 60000, "max_bytes": 1200},
        "through": 3, "ranges": 1, "bytes": 1200, "passes": 0,
        "pending": true, "limited": true, "checked_ranges": 2,
        "primary_read_bytes": 2400, "mirror_read_bytes": 2400, "written_bytes": 1200,
        "created": 1, "repaired_primary": 0, "repaired_mirror": 0,
        "work_us": 20, "max_work_us": 10
    });
    assert!(parsed(partial).limited);
    let recovering = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4, "external_bytes": 4800,
        "options": mirror(), "through": 12, "ranges": 4, "bytes": 4800, "passes": 1,
        "pending": false, "limited": false, "checked_ranges": 4,
        "primary_read_bytes": 9600, "mirror_read_bytes": 7200, "written_bytes": 2400,
        "created": 0, "repaired_primary": 2, "repaired_mirror": 1,
        "work_us": 40, "max_work_us": 12
    });
    parsed(recovering).check().expect("mixed repairs");
}

#[test]
fn impossible_mirror_accounting_is_rejected() {
    let base = status();
    for (field, value) in [
        ("external_through", json!(13)),
        ("external_ranges", json!(3)),
        ("through", json!(9)),
        ("ranges", json!(3)),
        ("bytes", json!(4801)),
        ("bytes", json!(0)),
        ("passes", json!(0)),
        ("pending", json!(true)),
        ("limited", json!(true)),
        ("checked_ranges", json!(3)),
        ("created", json!(5)),
        ("repaired_mirror", json!(1)),
        ("primary_read_bytes", json!(0)),
        ("mirror_read_bytes", json!(0)),
        ("written_bytes", json!(4801)),
        ("created", json!(0)),
        ("work_us", json!(0)),
        ("max_work_us", json!(41)),
        ("options", Value::Null),
    ] {
        let mut forged = base.clone();
        forged[field] = value;
        assert!(
            Status::parse(forged).is_err(),
            "forgery on {field} was accepted"
        );
    }
    let mut option = status();
    option["options"] = json!({"interval_ms": 60001, "max_bytes": 1});
    assert!(Status::parse(option).is_err());
    let mut cap = status();
    cap["options"] = json!({"interval_ms": 1000, "max_bytes": 4799});
    assert!(Status::parse(cap).is_err());
    let mut extra = status();
    extra["extra"] = json!(1);
    assert!(Status::parse(extra).is_err());
    let mut missing = status();
    missing.as_object_mut().unwrap().remove("repaired_mirror");
    assert!(Status::parse(missing).is_err());
}

#[test]
fn a_disabled_bind_may_not_publish_a_prefix_or_a_pass() {
    let mut disabled = status();
    for field in [
        "through",
        "ranges",
        "bytes",
        "passes",
        "checked_ranges",
        "primary_read_bytes",
        "mirror_read_bytes",
        "written_bytes",
        "created",
        "repaired_primary",
        "repaired_mirror",
        "work_us",
        "max_work_us",
    ] {
        disabled[field] = json!(1);
    }
    disabled["options"] = Value::Null;
    assert!(Status::parse(disabled).is_err());
}

#[test]
fn the_documented_repair_page_satisfies_every_invariant() {
    let page = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4, "external_bytes": 4800,
        "after": 3, "through": 6, "next": 6, "checked_ranges": 1,
        "primary_read_bytes": 2400, "mirror_read_bytes": 1200, "written_bytes": 1200,
        "created": 0, "repaired_primary": 1, "repaired_mirror": 0
    });
    Repair::parse(page.clone()).expect("bounded page");
    let finished = json!({
        "store_id": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "head": 12, "external_through": 12, "external_ranges": 4, "external_bytes": 4800,
        "after": 9, "through": 12, "next": null, "checked_ranges": 1,
        "primary_read_bytes": 1200, "mirror_read_bytes": 1200, "written_bytes": 0,
        "created": 0, "repaired_primary": 0, "repaired_mirror": 0
    });
    Repair::parse(finished).expect("finished page");
    for (field, value) in [
        ("after", json!(9)),
        ("through", json!(15)),
        ("next", json!(9)),
        ("next", Value::Null),
        ("checked_ranges", json!(4)),
        ("checked_ranges", json!(257)),
        ("repaired_primary", json!(2)),
        ("primary_read_bytes", json!(0)),
        ("mirror_read_bytes", json!(0)),
        ("written_bytes", json!(1201)),
    ] {
        let mut forged = page.clone();
        forged[field] = value;
        assert!(
            Repair::parse(forged).is_err(),
            "repair forgery on {field} was accepted"
        );
    }
    let mut extra = page;
    extra["written_bytes"] = json!(0);
    Repair::parse(extra.clone()).expect("an interrupted verified stage needs no new write");
    extra["extra"] = json!(1);
    assert!(Repair::parse(extra).is_err());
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
    edit(&|o| o.external_through = 13);
    edit(&|o| o.external_bytes = 0);
    edit(&|o| o.first_range_bytes = 0);
    edit(&|o| o.first_two_ranges_bytes = o.external_bytes);
    edit(&|o| o.mirror_ms = 25);
    edit(&|o| o.admission_disabled = 0);
    edit(&|o| o.admission_explicit = 0);
    edit(&|o| o.admission_default = 0);
    edit(&|o| o.admission_modes = 2);
    edit(&|o| o.protect_first_created = 0);
    edit(&|o| o.protect_first_written_bytes += 1);
    edit(&|o| o.protect_first_read_bytes += 1);
    edit(&|o| o.protect_passes = 0);
    edit(&|o| o.protect_created = 4);
    edit(&|o| o.protect_written_bytes += 1);
    edit(&|o| o.protect_primary_read_bytes += 1);
    edit(&|o| o.protect_mirror_read_bytes -= 1);
    edit(&|o| o.protect_checked_ranges -= 1);
    edit(&|o| o.protect_inventory_matches = 0);
    edit(&|o| o.healthy_passes = 0);
    edit(&|o| o.healthy_read_bytes += 1);
    edit(&|o| o.healthy_checked_ranges -= 1);
    edit(&|o| o.healthy_written_bytes = 1);
    edit(&|o| o.partial_through = 6);
    edit(&|o| o.partial_ranges = 2);
    edit(&|o| o.partial_bytes = 1);
    edit(&|o| o.partial_checked_ranges = 0);
    edit(&|o| o.partial_passes = 1);
    edit(&|o| o.partial_limited = 0);
    edit(&|o| o.partial_pending = 0);
    edit(&|o| o.partial_created = 2);
    edit(&|o| o.partial_written_bytes += 1);
    edit(&|o| o.partial_primary_read_bytes += 1);
    edit(&|o| o.partial_mirror_read_bytes -= 1);
    edit(&|o| o.partial_rechecks = 0);
    edit(&|o| o.partial_recheck_written_bytes = 1);
    edit(&|o| o.restart_passes = 0);
    edit(&|o| o.restart_created = 1);
    edit(&|o| o.restart_repaired = 1);
    edit(&|o| o.restart_written_bytes = 1);
    edit(&|o| o.restart_read_bytes += 1);
    edit(&|o| o.restart_inventory_matches = 0);
    edit(&|o| o.restart_immediate = 0);
    edit(&|o| o.paused_tier_through = 3);
    edit(&|o| o.paused_tier_moves = 1);
    edit(&|o| o.paused_mirror_created = 3);
    edit(&|o| o.paused_mirror_through = 9);
    edit(&|o| o.paused_answers = 0);
    edit(&|o| o.recover_cases = 2);
    edit(&|o| o.recover_created = 3);
    edit(&|o| o.recover_repaired_primary = 7);
    edit(&|o| o.recover_repaired_mirror = 3);
    edit(&|o| o.recover_written_bytes += 1);
    edit(&|o| o.recover_primary_read_bytes += 1);
    edit(&|o| o.recover_mirror_read_bytes -= 1);
    edit(&|o| o.recover_passes = 2);
    edit(&|o| o.repair_pages = 3);
    edit(&|o| o.repair_checked_ranges = 3);
    edit(&|o| o.repair_created = 1);
    edit(&|o| o.repair_repaired_primary = 3);
    edit(&|o| o.repair_repaired_mirror = 1);
    edit(&|o| o.repair_written_bytes += 1);
    edit(&|o| o.repair_primary_read_bytes -= 1);
    edit(&|o| o.repair_mirror_read_bytes += 1);
    edit(&|o| o.repair_finished = 0);
    edit(&|o| o.repair_usage_refusals = 2);
    edit(&|o| o.repair_missing_written_bytes += 1);
    edit(&|o| o.repair_missing_primary_read_bytes -= 1);
    edit(&|o| o.repair_missing_mirror_read_bytes += 1);
    edit(&|o| o.repair_wide_checked = 3);
    edit(&|o| o.repair_wide_written_bytes += 1);
    edit(&|o| o.repair_wide_primary_read_bytes -= 1);
    edit(&|o| o.repair_wide_mirror_read_bytes += 1);
    edit(&|o| o.charges_created = 1);
    edit(&|o| o.charges_repaired_mirror = 1);
    edit(&|o| o.charges_written_bytes += 2);
    edit(&|o| o.charges_shared_missing_case -= 2);
    edit(&|o| o.charges_shared_corrupt_case += 2);
    edit(&|o| o.charges_shared_read_bytes += 1);
    edit(&|o| o.charges_separate_read_bytes -= 1);
    edit(&|o| o.charges_saved_bytes += 1);
    edit(&|o| o.refuse_denied = 0);
    edit(&|o| o.refuse_written_bytes = 1);
    edit(&|o| o.refuse_repairs = 1);
    edit(&|o| o.refuse_overlap = 0);
    edit(&|o| o.refuse_older = 0);
    edit(&|o| o.refuse_malformed = 0);
    edit(&|o| o.refusals = 4);
    edit(&|o| o.answers_checks = 0);
    edit(&|o| o.answers_matches = 1);
    edit(&|o| o.answers_audit_transactions = 11);
    edit(&|o| o.answers_audit_events = 11);
    edit(&|o| o.answers_controls = 1);
    edit(&|o| o.answers_modes = 2);
    edit(&|o| o.answers_durable_through = 9);
    edit(&|o| o.answers_accounting = 0);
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
fn page_widths_and_endpoints_match_the_operator_contract() {
    assert_eq!(PAGE_DEFAULT, 32);
    assert!(page(1) && page(32) && page(256));
    assert!(!page(0) && !page(257));
    assert!(endpoint(0, 3) && endpoint(3, 3) && endpoint(12, 12));
    assert!(!endpoint(5, 3));
    assert_eq!(REPEAT_MS, 25);
    assert_eq!(SEALED_RANGES, 4);
    assert_eq!(SEALED, ROWS as u64 * SEALED_RANGES);
    assert_eq!(FIRST, ROWS as u64);
}
