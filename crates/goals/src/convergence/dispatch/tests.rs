use super::clock::{
    BoundRow, GROUP_SAVED_ROUNDS, ROUND_NS, Row, Schedule, dispatch_bound, evaluate,
    persistence_bound, solve,
};
use super::envelope;
use serde_json::json;

fn bound_row(label: &str, budget_ns: u64, base_ns: u64, unit_ns: u64) -> BoundRow {
    BoundRow {
        label: label.to_string(),
        budget_ns,
        count: 1,
        rounds: 1,
        wire_ns: 0,
        caller_ns: 0,
        local_ns: 0,
        base_ns,
        unit_ns,
    }
}

fn row(label: &str, budget_ns: u64, base_ns: u64) -> Row {
    Row {
        label: label.to_string(),
        budget_ns,
        count: 1,
        wire_bytes: 0,
        wire_ns: 0,
        caller_ns: 0,
        saved_ns: 0,
        base_ns,
        rounds: 1,
        grouped_rounds: 1,
        dependent: false,
        steady: false,
    }
}

#[test]
fn envelope_rejects_untrusted_receipts() {
    assert!(envelope(b"{}", b"{}").is_err());
    assert!(envelope(b"[]", b"[]").is_err());
    let note = super::FINITE_NOTE;
    assert!(envelope(note, note).is_err());
}

#[test]
fn impossible_even_at_zero_reports_first_failing_row() {
    let rows = [
        bound_row("fits", 100, 0, 1),
        bound_row("first-bad", 100, 101, 1),
        bound_row("later-bad", 100, 110, 1),
    ];
    let result = solve(&rows).unwrap();
    assert_eq!(result.max_ns, None);
    assert_eq!(result.first_failing_row, "first-bad");
    assert_eq!(result.next_ns, 0);
    assert_eq!(result.witness.row, "first-bad");
    assert_eq!(result.witness.last_ns, None);
    assert_eq!(result.witness.last_used_ns, None);
    assert_eq!(result.witness.next_ns, 0);
    assert_eq!(result.witness.next_used_ns, 101);
    assert_eq!(result.witness.next_excess_ns, 1);
}

#[test]
fn integer_boundaries_cover_all_rows_and_ties() {
    let rows = [
        bound_row("loose", 1_000, 100, 3),
        bound_row("tight-a", 100, 90, 2),
        bound_row("tight-b", 100, 90, 2),
    ];
    let result = solve(&rows).unwrap();
    assert_eq!(result.max_ns, Some(5));
    assert_eq!(result.next_ns, 6);
    assert_eq!(result.first_failing_row, "tight-a");
    assert_eq!(result.witness.last_ns, Some(5));
    assert_eq!(result.witness.last_used_ns, Some(100));
    assert_eq!(result.witness.next_used_ns, 102);
    assert_eq!(result.witness.next_excess_ns, 2);

    let zero = solve(&[bound_row("exact", 101, 101, 1)]).unwrap();
    assert_eq!(zero.max_ns, Some(0));
    assert_eq!(zero.next_ns, 1);
    assert_eq!(zero.witness.last_used_ns, Some(101));
    assert_eq!(zero.witness.next_used_ns, 102);

    let exact_zero = Row {
        base_ns: 101,
        ..row("odd", 100, 101)
    };
    assert_eq!(exact_zero.local_ns(50).unwrap(), 51);
    assert_eq!(exact_zero.local_ns(0).unwrap(), 0);
    assert_eq!(exact_zero.local_ns(100).unwrap(), 101);
}

#[test]
fn two_schedules_save_only_six_rounds_for_dependent_views() {
    let dependent = Row {
        label: "Reply:2".to_string(),
        budget_ns: 120_832,
        count: 1,
        wire_bytes: 0,
        wire_ns: 4_640,
        caller_ns: 16_000,
        saved_ns: ROUND_NS * GROUP_SAVED_ROUNDS,
        base_ns: 19_800,
        rounds: 14,
        grouped_rounds: 8,
        dependent: true,
        steady: false,
    };
    let other = Row {
        label: "Guarded:2".to_string(),
        budget_ns: 75_520,
        count: 1,
        wire_bytes: 0,
        wire_ns: 3_344,
        caller_ns: 0,
        saved_ns: 0,
        base_ns: 11_400,
        rounds: 5,
        grouped_rounds: 5,
        dependent: false,
        steady: false,
    };
    let rows = [dependent.clone(), other.clone()];
    assert_eq!(dependent.rounds_for(Schedule::Scalar), 14);
    assert_eq!(dependent.rounds_for(Schedule::Grouped), 8);
    assert_eq!(other.rounds_for(Schedule::Grouped), 5);

    let scalar = solve(&persistence_bound(&rows, Schedule::Scalar, 100, 2_000).unwrap()).unwrap();
    let grouped = solve(&persistence_bound(&rows, Schedule::Grouped, 100, 2_000).unwrap()).unwrap();
    assert_eq!(scalar.max_ns, Some(24_392));
    assert_eq!(scalar.next_ns, 24_393);
    assert_eq!(scalar.first_failing_row, "Reply:2");
    assert_eq!(grouped.max_ns, Some(40_776));
    assert_eq!(grouped.next_ns, 40_777);
    assert_eq!(grouped.first_failing_row, "Guarded:2");
    assert_eq!(scalar.witness.caller_ns + grouped.witness.caller_ns, 16_000);

    let dispatch_scalar =
        solve(&dispatch_bound(&rows, Schedule::Scalar, 100, 1_000, 32_000).unwrap()).unwrap();
    let dispatch_grouped =
        solve(&dispatch_bound(&rows, Schedule::Grouped, 100, 1_000, 32_000).unwrap()).unwrap();
    assert_eq!(dispatch_scalar.max_ns, Some(1_456));
    assert_eq!(dispatch_grouped.max_ns, Some(3_755));
    assert_eq!(dispatch_grouped.first_failing_row, "Guarded:2");
}

#[test]
fn grid_distinguishes_zero_work_from_positive_prices() {
    let rows = (0..14)
        .map(|index| Row {
            label: format!("row:{index}"),
            ..row("row", 1_000_000, 100)
        })
        .collect::<Vec<_>>();
    let report = evaluate(&rows).unwrap();
    assert_eq!(report.persistence.len(), 30);
    assert_eq!(report.flight.len(), 24);
    assert_eq!(report.dispatch.len(), 120);
    let zero = report
        .dispatch
        .iter()
        .find(|entry| {
            entry["schedule"] == "scalar"
                && entry["flight_ns"] == 0
                && entry["device_ns"] == 0
                && entry["local_pct"] == 0
        })
        .unwrap();
    assert_eq!(zero["max_dispatch_ns"], json!(1_000_000));
    assert_eq!(zero["hypothetical_zero_service"], json!(true));
    assert_eq!(zero["zero_flight"], json!(true));
    assert_eq!(zero["zero_protected_time"], json!(true));
    assert_eq!(zero["positive_prices"], json!(false));
    let finite = report
        .dispatch
        .iter()
        .find(|entry| {
            entry["schedule"] == "scalar"
                && entry["flight_ns"] == 500
                && entry["device_ns"] == 16_000
                && entry["local_pct"] == 100
        })
        .unwrap();
    assert_eq!(finite["max_dispatch_ns"], json!(982_900));
    assert_eq!(finite["hypothetical_zero_service"], json!(false));
    assert_eq!(finite["positive_prices"], json!(true));
}
