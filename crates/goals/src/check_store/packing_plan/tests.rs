//! Strict validator cases: every plan counter, the measured decisions and
//! untrusted extremes.

use super::*;

#[test]
fn the_recorded_shape_passes_and_each_decision_is_checked() {
    validate(true, Some(fixture())).expect("valid observation");
    assert!(validate(true, None).is_err());
    validate(false, None).expect("a failed run needs no evidence");
    let base = fixture();
    let mut cases: Vec<Observation> = Vec::new();
    let mut edit = |change: &dyn Fn(&mut Observation)| {
        let mut value = base;
        change(&mut value);
        cases.push(value);
    };
    edit(&|o| o.rows = 2);
    edit(&|o| o.hot_rows = 2);
    edit(&|o| o.head += 1);
    edit(&|o| o.through -= 1);
    edit(&|o| o.ranges = 0);
    edit(&|o| o.compact_stored = o.dense_stored);
    edit(&|o| o.dense_stored = o.temporal_stored);
    edit(&|o| o.temporal_stored = 0);
    edit(&|o| o.compact_lengths[1] += 1);
    edit(&|o| o.dense_lengths[0] += 1);
    edit(&|o| o.dense_lengths[2] += 1);
    edit(&|o| o.temporal_lengths[0] += 1);
    edit(&|o| o.temporal_lengths[2] += 1);
    edit(&|o| o.temporal_lengths[1] += 1);
    edit(&|o| o.planned_lengths[2] += 1);
    edit(&|o| o.adaptive_lengths[1] += 1);
    edit(&|o| o.adaptive_lengths[2] += 1);
    edit(&|o| o.cold_lengths[2] += 1);
    edit(&|o| o.first_gain -= 1);
    edit(&|o| o.last_gain += 1);
    edit(&|o| o.planned_middle_spans = 1);
    edit(&|o| o.adaptive_middle_spans = 2);
    edit(&|o| o.adaptive_last_spans = 1);
    edit(&|o| o.answers -= 1);
    edit(&|o| o.audits = 0);
    edit(&|o| o.refusals = 1);
    edit(&|o| o.recovered_layout = false);
    edit(&|o| o.recovered.mode = Mode::Adaptive);
    edit(&|o| o.recovered.saved_bytes = 1);
    edit(&|o| o.disabled.head = 0);
    edit(&|o| o.disabled.store_id[0] ^= 1);
    edit(&|o| o.cold.store_id[0] ^= 1);
    edit(&|o| o.cold.selected = 2);
    edit(&|o| o.planned.read_cost_bytes = 1);
    edit(&|o| o.adaptive.evicted = u64::MAX);
    edit(&|o| {
        o.adaptive.evicted = 1;
        o.adaptive.resident -= 1;
    });
    edit(&|o| o.recovered.optimal_saved_bytes = 1);
    edit(&|o| o.recovered.head = HEAD + 1);
    edit(&|o| {
        o.compact_lengths[0] += 1;
        o.compact_stored += 1;
    });
    edit(&|o| {
        o.last_gain -= 1;
        o.adaptive_lengths[2] += 1;
        o.adaptive.output_bytes += 1;
        o.adaptive.saved_bytes -= 1;
        o.adaptive.score_units -= 8;
        o.late = Plan {
            observations: o.late.observations,
            resident: o.late.resident,
            ..o.adaptive
        };
    });
    edit(&|o| o.late.observations = 1);
    edit(&|o| o.planned.capacity = CAPACITY);
    edit(&|o| o.cold.observations = HITS);
    edit(&|o| o.adaptive.observations = HITS - 1);
    edit(&|o| o.adaptive.candidate_reads = 0);
    edit(&|o| o.adaptive.selected_reads = HITS);
    edit(&|o| o.adaptive.score_units -= 1);
    edit(&|o| o.adaptive.penalty_units = 1);
    edit(&|o| {
        o.adaptive.saved_bytes = o.first_gain;
    });
    edit(&|o| {
        o.compact_lengths = [1, 1, 1];
    });
    // Last link is no longer the due saving.
    edit(&|o| {
        o.last_gain = o.first_gain + 1;
        o.adaptive_lengths[2] -= 1;
        o.adaptive.saved_bytes = o.last_gain;
        o.adaptive.output_bytes = o.planned.output_bytes - 1;
        o.adaptive.score_units = o.last_gain * 8;
    });
    assert!(
        validate_recorded(|id| id != "packing.plan_audit", Some(base)).is_err(),
        "missing plan check was accepted"
    );
    for (index, case) in cases.iter().enumerate() {
        assert!(
            validate(true, Some(*case)).is_err(),
            "forgery {index} was accepted"
        );
    }
}

#[test]
fn parse_requires_the_twenty_two_fields_and_refuses_untrusted_extremes() {
    let good = serde_json::to_value(fixture().planned).unwrap();
    Plan::parse(good.clone()).unwrap();
    let mut extra = good.clone();
    extra["docs"] = serde_json::json!(1);
    let mut missing = good.clone();
    missing.as_object_mut().unwrap().remove("score_units");
    let mut text = good.clone();
    text["mode"] = serde_json::json!("wide");
    let mut huge = good;
    huge["head"] = serde_json::json!(u64::MAX);
    huge["through"] = serde_json::json!(u64::MAX);
    huge["transactions"] = serde_json::json!(u64::MAX);
    huge["independent_bytes"] = serde_json::json!(u64::MAX);
    huge["output_bytes"] = serde_json::json!(u64::MAX);
    huge["optimal_saved_bytes"] = serde_json::json!(u64::MAX);
    huge["greedy_saved_bytes"] = serde_json::json!(u64::MAX);
    huge["penalty_units"] = serde_json::json!(u64::MAX);
    for value in [extra, missing, text, huge, serde_json::json!([])] {
        assert!(Plan::parse(value).is_err());
    }
}

#[test]
fn inactive_policies_report_no_plan_counters() {
    let base = fixture().planned;
    for mode in [Mode::Off, Mode::Independent, Mode::Temporal] {
        let plan = Plan {
            mode,
            transactions: 0,
            batches: 0,
            capacity: 0,
            candidates: 0,
            selected: 0,
            independent_bytes: 0,
            output_bytes: 0,
            saved_bytes: 0,
            greedy_saved_bytes: 0,
            optimal_saved_bytes: 0,
            score_units: 0,
            ..base
        };
        plan.check().expect("inactive plan");
        assert!(
            Plan {
                transactions: 1,
                batches: 1,
                ..plan
            }
            .check()
            .is_err()
        );
    }
    let active = Plan {
        mode: Mode::Independent,
        ..base
    };
    assert!(active.check().is_err());
    assert!(base.disabled().is_err());
    let disabled = Plan {
        mode: Mode::Off,
        batches: 0,
        transactions: 0,
        candidates: 0,
        selected: 0,
        independent_bytes: 0,
        output_bytes: 0,
        saved_bytes: 0,
        greedy_saved_bytes: 0,
        optimal_saved_bytes: 0,
        score_units: 0,
        ..base
    };
    disabled.disabled().expect("strict control");
}

#[test]
fn plan_accepts_sealed_churn_and_a_full_window_but_not_phantom_work() {
    let idle = fixture().recovered;
    let churn = Plan {
        mode: Mode::Adaptive,
        capacity: CAPACITY,
        observations: u64::MAX,
        resident: CAPACITY,
        evicted: u64::MAX - CAPACITY,
        batches: 1,
        transactions: 3,
        independent_bytes: 400,
        output_bytes: 400,
        ..idle
    };
    churn.check().unwrap();
    for p in [
        Plan {
            evicted: u64::MAX,
            ..churn
        },
        Plan {
            greedy_saved_bytes: 1,
            ..churn
        },
        Plan {
            candidate_reads: 1,
            ..churn
        },
        Plan {
            selected: 1,
            ..churn
        },
        Plan {
            candidates: 1,
            ..churn
        },
        Plan {
            output_bytes: 1,
            independent_bytes: 1,
            ..churn
        },
    ] {
        assert!(p.check().is_err());
    }
}

#[test]
fn the_observed_reply_round_trips_the_documented_fields() {
    let value = serde_json::to_value(fixture().adaptive).unwrap();
    let parsed = Plan::parse(value.clone()).unwrap();
    assert_eq!(parsed, fixture().adaptive);
    assert_eq!(value.as_object().unwrap().len(), 22);
    assert_eq!(value["mode"], serde_json::json!("adaptive"));
}
