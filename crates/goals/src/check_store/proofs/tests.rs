use super::*;

fn broken(change: impl Fn(&mut Observation)) -> Result<(), GoalError> {
    let mut observation = super::fixture();
    change(&mut observation);
    validate(true, Some(observation))
}

#[test]
fn the_recorded_fixture_is_accepted_and_must_exist_for_a_passed_audit() {
    let observation = super::fixture();
    validate(true, Some(observation)).unwrap();
    validate(false, None).unwrap();
    assert!(validate(false, Some(observation)).is_err());
    assert!(validate(true, None).is_err());
    assert_eq!(observation.record_bytes, 224);
    assert!(observation.dependent_shared.reuses == observation.dependent_shared.anchor_reads);
    assert_eq!(observation.dependent_unshared.reuses, 0);
}

#[test]
fn the_fixture_or_record_size_cannot_change() {
    for change in [
        |o: &mut Observation| o.head = 1,
        |o: &mut Observation| o.through = 2,
        |o: &mut Observation| o.ranges = 0,
        |o: &mut Observation| o.width = 2,
        |o: &mut Observation| o.record_bytes = 223,
        |o: &mut Observation| o.answers = 2,
        |o: &mut Observation| o.repeats = 2,
        |o: &mut Observation| o.rebinds = 1,
        |o: &mut Observation| o.refusals = 1,
        |o: &mut Observation| o.damaged_refusals = 0,
        |o: &mut Observation| o.intact_matches = 0,
        |o: &mut Observation| o.rows = 2,
    ] {
        assert!(broken(change).is_err());
    }
}

#[test]
fn a_dependent_lookup_must_use_one_record_and_reuse_the_anchor() {
    assert!(
        broken(|o| {
            o.dependent_shared.catalog_lookups = 2;
            o.dependent_shared.catalog_bytes = 448;
            o.dependent_shared.reuses = 2;
        })
        .is_err()
    );
    assert!(broken(|o| o.dependent_shared.anchor_bytes += 1).is_err());
    assert!(broken(|o| o.dependent_shared.frame_bytes += 1).is_err());
    assert!(broken(|o| o.dependent_unshared.catalog_lookups = 1).is_err());
    assert!(
        broken(|o| {
            o.dependent_unshared.reuses = 1;
            o.dependent_unshared.reused_bytes = o.planned_lengths[0];
        })
        .is_err()
    );
    assert!(broken(|o| o.independent.anchor_reads = 1).is_err());
    assert!(broken(|o| o.adaptive_shared.anchor_bytes -= 1).is_err());
}

#[test]
fn repeated_hot_feed_and_rebind_totals_are_exact() {
    assert!(broken(|o| o.repeated.frame_reads -= 1).is_err());
    assert!(broken(|o| o.repeated.catalog_bytes -= 224).is_err());
    assert!(broken(|o| o.repeated.anchor_reads = 2).is_err());
    assert!(broken(|o| o.rebound.catalog_lookups = 2).is_err());
    assert!(broken(|o| o.fresh.catalog_lookups = 1).is_err());
}

#[test]
fn whole_and_local_reads_cannot_count_proof_work() {
    assert!(broken(|o| o.whole.frame_reads = 1).is_err());
    assert!(broken(|o| o.local.through = 3).is_err());
    assert!(broken(|o| o.local.head = 6).is_err());
    assert!(broken(|o| o.whole.shared = true).is_err());
}

#[test]
fn cached_lookups_charge_a_single_record_and_the_two_returned_spans() {
    for change in [
        |o: &mut Observation| o.cache_cold.cache_bytes = 224,
        |o: &mut Observation| o.cache_cold.through = 3,
        |o: &mut Observation| o.cache_warm.cache_lookups = 2,
        |o: &mut Observation| o.cache_warm.catalog_bytes = 224,
        |o: &mut Observation| o.cache_warm.reused_bytes = 0,
        |o: &mut Observation| o.cache_warm.anchor_bytes = 0,
        |o: &mut Observation| o.cache_saved_bytes = u64::MAX,
        |o: &mut Observation| o.cache_whole_bytes += 1,
        |o: &mut Observation| o.planned_lengths[0] = u64::MAX,
        |o: &mut Observation| o.fenced = 0,
    ] {
        assert!(broken(change).is_err());
    }
    let mut r = super::fixture().cache_warm;
    r.cache_bytes = 9332;
    r.reused_bytes = 9332;
    assert!(r.reused_bytes > r.frame_bytes);
    r.check().unwrap();
    for n in [0, 151, 189, 9333, u64::MAX] {
        r.cache_bytes = n;
        r.reused_bytes = n;
        assert!(r.check().is_err());
    }
}

#[test]
fn inconsistent_replies_and_foreign_stores_are_rejected() {
    let mut observation = super::fixture();
    observation.independent.store_id = [9; 16];
    assert!(validate(true, Some(observation)).is_err());

    let mut reply = super::fixture().dependent_shared;
    reply.frame_reads += 1;
    assert!(reply.check().is_err());
    reply.frame_reads -= 1;
    reply.cache_lookups = 1;
    assert!(reply.check().is_err());
    reply.cache_lookups = 0;
    reply.mode = Mode::Whole;
    assert!(reply.check().is_err());

    let value = serde_json::to_value(super::fixture().fresh).unwrap();
    assert!(Reply::parse(value.clone()).is_ok());
    let mut extra = value.as_object().unwrap().clone();
    extra.insert("extra".into(), serde_json::json!(1));
    assert!(Reply::parse(serde_json::Value::Object(extra)).is_err());
    let mut forged = value.as_object().unwrap().clone();
    forged.insert("frame_reads".into(), serde_json::json!(1));
    forged.remove("frame_bytes");
    assert!(Reply::parse(serde_json::Value::Object(forged)).is_err());
}

#[test]
fn recorded_evidence_must_agree_with_the_v18_plan_and_its_checks() {
    let plan = crate::check_store::packing_plan::fixture();
    let observation = super::fixture();
    let all = |_id: &str| true;
    validate_recorded(all, Some(plan), Some(observation)).unwrap();
    assert!(validate_recorded(|id| id == "proof.audit", Some(plan), Some(observation)).is_err());
    assert!(validate_recorded(|_| false, Some(plan), Some(observation)).is_err());
    assert!(validate_recorded(all, None, Some(observation)).is_err());
    assert!(validate_recorded(|_| true, Some(plan), None).is_err());

    let mut wrong = observation;
    wrong.planned_lengths[1] += 1;
    assert!(validate_recorded(all, Some(plan), Some(wrong)).is_err());
    let mut store = observation;
    store.fresh.store_id = [4; 16];
    assert!(validate_recorded(all, Some(plan), Some(store)).is_err());
}
