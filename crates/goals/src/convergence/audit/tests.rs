use super::super::simulation::{Demand, Model, Outcome};
use super::verify;

const BURST: u128 = 120;
const CHARGES: [u128; 8] = [0, 3, 3, 5, 0, 0, 0, 1];

fn demand(
    from_s: u128,
    to_s: u128,
    due_bytes: u128,
    capacity_per_s: [u128; 8],
    foreground_per_s: [u128; 8],
) -> Demand {
    Demand {
        from_s,
        to_s,
        capacity_per_s,
        foreground_per_s,
        repair_charge: CHARGES,
        repair_unit_bytes: 10,
        due_bytes,
        audit_pool_per_s: 0,
        search_per_s: 0,
    }
}

fn base_phases() -> Vec<Demand> {
    let fg_early: [u128; 8] = [1, 0, 0, 1, 0, 0, 0, 1];
    let caps_early: [u128; 8] = [
        1_000_000,
        50_000_000,
        50_000_000,
        100_000_000,
        1_000_000,
        1_000_000,
        1_000_000,
        300_000_000,
    ];
    let caps_week: [u128; 8] = [
        1_000_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000, 500_000, 1_000_000,
    ];
    let fg_late: [u128; 8] = [1, 0, 0, 1, 0, 0, 1_000_000, 1];
    let caps_month: [u128; 8] = [
        1_000_000, 30_000, 30_000, 100_000, 1_000_000, 1_000_000, 500_000, 1_000_000,
    ];
    vec![
        demand(0, BURST, 60_000_000_000, caps_early, fg_early),
        demand(BURST, 900, 450_000_000_000, caps_early, fg_early),
        demand(900, 604_800, 600_000_000_000, caps_week, fg_late),
        demand(604_800, 2_592_000, 900_000_000_000, caps_month, fg_late),
    ]
}

fn priority_phases() -> Vec<Demand> {
    let mut phases = base_phases();
    for phase in &mut phases {
        phase.foreground_per_s[1] = 2_000_000;
    }
    phases
}

fn scheduled_total(phases: &[Demand], index: usize) -> u128 {
    let mut previous = 0u128;
    let mut total = 0u128;
    for phase in phases {
        let delta = phase.due_bytes - previous;
        previous = phase.due_bytes;
        let span = phase.to_s - phase.from_s;
        let repair = (phase.repair_charge[index] * delta).div_ceil(phase.repair_unit_bytes);
        total += phase.foreground_per_s[index] * span + repair;
    }
    total
}

fn model_from_phases(phases: Vec<Demand>, recovery_first: bool) -> Model {
    let cost_pool_bytes = scheduled_total(&phases, 1);
    let cost_link_bytes = scheduled_total(&phases, 5);
    Model {
        phases,
        stored_bytes: 1_000,
        growing_space_bytes: 1,
        available_bytes: 2,
        memory_bytes: 1,
        memory_limit: 2,
        guard_window_ns: 100,
        ordered_ns_per_s: 200,
        payload_growth_bytes: 0,
        private_slots_bytes: 0,
        cost_pool_bytes,
        cost_link_bytes,
        recovery_first,
        queue_limit_ms: 40,
    }
}

fn base_model() -> Model {
    model_from_phases(base_phases(), false)
}

fn base_pair() -> (Model, Outcome) {
    let model = base_model();
    let out = model.run(0, true).unwrap();
    (model, out)
}

#[test]
fn accepts_consistent_baseline_and_exact_aggregates() {
    let (model, out) = base_pair();
    assert!(verify(&model, &out).is_ok());
    assert_eq!(out.failed, 2u8 | 8u8);
    assert_eq!(out.queue_breaches, 1u8 << 6);
    assert_eq!(out.terminal_queues, 1u8 << 6);
    assert_eq!(out.peak_queue_ms, 2_591_100_000);
    assert_eq!(out.urgent_shortfall, 300_000_000_000);
    assert_eq!(out.weekly_shortfall, 0);
    assert_eq!(out.final_repair_debt, 101_280_000_000);
    assert_eq!(out.phases[0].limiting, vec!["pool_bytes", "source_bytes"]);
    assert_eq!(out.phases[1].limiting, vec!["pool_bytes", "source_bytes"]);
    assert!(out.phases[2].limiting.is_empty());
    assert_eq!(out.phases[3].limiting, vec!["pool_bytes", "source_bytes"]);
}

#[test]
fn rejects_endpoint_and_length_corruption() {
    let (mut model, out) = base_pair();
    model.phases.pop();
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[0].from_s = 1;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[0].to_s = 900;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[1].to_s = 901;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[2].from_s = 901;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[3].to_s = 2_592_001;
    assert!(verify(&model, &out).is_err());

    let (model, mut out) = base_pair();
    out.phases.pop();
    assert!(verify(&model, &out).is_err());
}

#[test]
fn rejects_due_schedule_and_exact_urgent_obligation() {
    let (mut model, out) = base_pair();
    model.phases[0].due_bytes -= 1;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[1].due_bytes += 1;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[1].due_bytes = 450_000_000_001;
    model.phases[2].due_bytes = 600_000_000_000;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[2].due_bytes = 449_999_999_999;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[2].due_bytes = 900_000_000_001;
    assert!(verify(&model, &out).is_err());
}

#[test]
fn rejects_nonmaximal_restoration_and_trace_restored() {
    let (model, out) = base_pair();
    let mut bad = out.clone();
    bad.phases[3].restored_bytes += 1;
    bad.phases[3].overdue_bytes -= 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[0].restored_bytes -= 1;
    bad.phases[0].overdue_bytes += 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[0].overdue_bytes += 1;
    assert!(verify(&model, &bad).is_err());
}

#[test]
fn rejects_sharp_rounding_and_model_boundary_changes() {
    let (model, out) = base_pair();
    let mut bad = out.clone();
    bad.phases[3].restored_bytes = 198_720_000_001;
    bad.phases[3].overdue_bytes = 101_279_999_999;
    assert!(verify(&model, &bad).is_err());

    let (mut model, _) = base_pair();
    model.phases[3].capacity_per_s[1] = 30_001;
    let out = model.run(0, true).unwrap();
    assert!(verify(&model, &out).is_ok());

    let (mut model, out) = base_pair();
    model.phases[3].repair_charge[1] = 4;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[3].repair_unit_bytes = 11;
    assert!(verify(&model, &out).is_err());
}

#[test]
fn enforces_priority_direction_and_maximal_common_bound() {
    let phases = priority_phases();
    let foreground = model_from_phases(phases, false);
    let out_foreground = foreground.run(0, true).unwrap();
    assert!(verify(&foreground, &out_foreground).is_ok());

    let recovery = model_from_phases(priority_phases(), true);
    let out_recovery = recovery.run(0, true).unwrap();
    assert!(verify(&recovery, &out_recovery).is_ok());
    assert_ne!(
        out_foreground.phases[0].restored_bytes,
        out_recovery.phases[0].restored_bytes
    );
    assert!(verify(&recovery, &out_foreground).is_err());
    assert!(verify(&foreground, &out_recovery).is_err());
}

#[test]
fn rejects_trace_served_debt_and_hidden_debt() {
    let (model, out) = base_pair();
    let mut bad = out.clone();
    bad.phases[3].served[6] += 1;
    bad.phases[3].debt[6] -= 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[1].debt[1] += 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[2].repair[1] += 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[3].debt[6] = 0;
    assert!(verify(&model, &bad).is_err());
}

#[test]
fn enforces_limiting_names_including_contradictory_blockers() {
    let (model, out) = base_pair();
    let mut bad = out.clone();
    bad.phases[0].limiting = vec!["pool_bytes"];
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[0].limiting = vec!["pool_bytes", "source_bytes", "fast_link_bytes"];
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[0].limiting = vec!["pool_bytes", "source_bytes", "pool_bytes"];
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[3].limiting = vec!["source_bytes", "pool_bytes"];
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.phases[2].limiting = vec!["pool_bytes"];
    assert!(verify(&model, &bad).is_err());
}

#[test]
fn observes_queue_latency_flags_and_strict_limit_boundary() {
    let (model, out) = base_pair();
    let mut bad = out.clone();
    bad.peak_queue_ms += 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.peak_queue_ms = 0;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.queue_breaches ^= 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.terminal_queues = 0;
    assert!(verify(&model, &bad).is_err());

    let mut model = base_model();
    model.queue_limit_ms = 2_591_100_000;
    let out = model.run(0, true).unwrap();
    assert_eq!(out.queue_breaches, 0);
    assert_eq!(out.terminal_queues, 1u8 << 6);
    assert!(verify(&model, &out).is_ok());

    model.queue_limit_ms -= 1;
    assert!(verify(&model, &out).is_err());
    assert_eq!(model.run(0, true).unwrap().queue_breaches, 1 << 6);
}

#[test]
fn enforces_deadlines_aggregates_and_budget_mask() {
    let (model, out) = base_pair();
    let mut bad = out.clone();
    bad.urgent_shortfall += 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.weekly_shortfall = 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.final_repair_debt -= 1;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.failed &= !2;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.failed |= 4;
    assert!(verify(&model, &bad).is_err());

    let mut bad = out.clone();
    bad.failed = 64;
    assert!(verify(&model, &bad).is_err());
}

#[test]
fn audits_stock_headroom_budget_mask() {
    let (mut model, out) = base_pair();
    model.growing_space_bytes = 3;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.memory_bytes = 3;
    assert!(verify(&model, &out).is_err());

    let (model, mut out) = base_pair();
    out.failed |= 32;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.growing_space_bytes = 2;
    model.memory_bytes = 2;
    assert!(verify(&model, &out).is_ok());
}

#[test]
fn audits_cost_totals_from_scheduled_demand() {
    let (mut model, out) = base_pair();
    model.cost_pool_bytes += 1;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.cost_link_bytes += 1;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.cost_pool_bytes = model.cost_pool_bytes.saturating_sub(1);
    assert!(verify(&model, &out).is_err());

    let mut phases = base_phases();
    phases[0].repair_charge[5] = 1;
    let mut model = model_from_phases(phases, false);
    let out = model.run(0, true).unwrap();
    assert!(verify(&model, &out).is_ok());
    model.cost_link_bytes -= 1;
    assert!(verify(&model, &out).is_err());
}

#[test]
fn rejects_malformed_timing_and_observation_metadata() {
    let (mut model, out) = base_pair();
    model.guard_window_ns = 0;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.ordered_ns_per_s = 99;
    assert!(verify(&model, &out).is_err());
}

#[test]
fn rejects_malformed_and_overflowing_values_without_panicking() {
    let (mut model, out) = base_pair();
    model.phases[0].repair_unit_bytes = 0;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[0].capacity_per_s[4] = 0;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[3].foreground_per_s[0] = u128::MAX;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[3].due_bytes = u128::MAX;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[0].capacity_per_s[0] = u128::MAX;
    assert!(verify(&model, &out).is_err());

    let (mut model, out) = base_pair();
    model.phases[0].repair_charge[7] = u128::MAX;
    assert!(verify(&model, &out).is_err());

    let (model, mut out) = base_pair();
    out.phases[0].debt[0] = u128::MAX;
    assert!(verify(&model, &out).is_err());
}
