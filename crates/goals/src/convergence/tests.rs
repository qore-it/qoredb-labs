use super::*;
use plan::{Authority, Device, Priority, Repair};
use simulation::Model;

const RAW: &[u8] = include_bytes!("../../../../docs/research/convergence-plan.json");
const SOURCES: &[u8] = include_bytes!("../../../../docs/research/convergence-sources.json");

fn small() -> Value {
    let mut p: Value = serde_json::from_slice(RAW).unwrap();
    for axis in ["placement", "terms", "indexed_eighths"] {
        p["grid"][axis] = json!([p["grid"][axis][0]]);
    }
    p["scenarios"] = json!([p["scenarios"][0], p["scenarios"][6]]);
    p["experiment_budget"] = json!(4);
    p
}

#[test]
fn cartesian_plan_is_frozen_and_bound_to_the_sources() {
    let (p, _, grid) = Plan::parse(RAW, SOURCES).unwrap();
    assert_eq!(grid.len(), 468);
    assert_eq!(
        grid.iter()
            .filter(|d| d.serving == plan::Serving::Scan)
            .count(),
        36
    );
    assert_eq!(p.scenarios.len(), 7);
    let unique = grid
        .iter()
        .map(|d| d.id())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(unique.len(), grid.len());
    let mut content = SOURCES.to_vec();
    content.push(b' ');
    assert!(Plan::parse(RAW, &content).is_err());
    for (path, value) in [
        ("/qualification_evidence", json!(true)),
        ("/grid/priority", json!(["recovery"])),
        ("/grid/authority", json!(["cells"])),
        ("/grid/repair", json!(["unit", "unit"])),
        ("/grid/indexed_eighths", json!([9])),
        ("/scenarios/1/pb", json!(2)),
        ("/scenarios/1/id", json!("local-floor")),
        ("/scenarios/0/device", json!("protected")),
        ("/scenarios/0/helper_pct", json!(0)),
        ("/scenarios/1/due", json!(0)),
        ("/scenarios/1/capacity_pct", json!(u64::MAX)),
        ("/window/max_positions", json!(9)),
        ("/window/voter_bytes", json!(64)),
        ("/repair/pack_bytes", json!(0)),
        ("/experiment_budget", json!(0)),
    ] {
        let mut v = small();
        *v.pointer_mut(path).unwrap() = value;
        assert!(
            Plan::parse(&serde_json::to_vec(&v).unwrap(), SOURCES).is_err(),
            "{path}"
        );
    }
    let mut v = small();
    v["winner"] = json!("indexed");
    assert!(Plan::parse(&serde_json::to_vec(&v).unwrap(), SOURCES).is_err());
}

#[test]
fn a_new_clock_does_not_erase_storage_work_or_the_durable_prefix() {
    let (p, base, grid) = Plan::parse(RAW, SOURCES).unwrap();
    let case = p
        .scenarios
        .iter()
        .find(|s| s.device == Device::Local)
        .unwrap();
    let mut fast = case.clone();
    fast.device = Device::Protected;
    let d = grid[0];
    let local = Model::build(&p, &base, case, d).unwrap();
    let hypothetical = Model::build(&p, &base, &fast, d).unwrap();
    let durable = (646_641 + 8_000 + 16_384 + 5_000 + 2_000) * 10_594u128;
    let scan = grid
        .iter()
        .find(|d| d.serving == plan::Serving::Scan)
        .unwrap();
    let scan = Model::build(&p, &base, case, *scan).unwrap();
    assert_eq!(scan.ordered_ns_per_s, durable + 52_967 * 200);
    assert!(local.ordered_ns_per_s > scan.ordered_ns_per_s);
    let side = Model::build(
        &p,
        &base,
        case,
        plan::Design {
            serving: plan::Serving::Side,
            ..d
        },
    )
    .unwrap();
    assert_eq!(scan.ordered_ns_per_s, side.ordered_ns_per_s);
    assert!(side.cost_pool_bytes > local.cost_pool_bytes);
    assert_eq!(local.cost_pool_bytes, hypothetical.cost_pool_bytes);
    assert_eq!(
        local.ordered_ns_per_s - hypothetical.ordered_ns_per_s,
        (646_641 - 32_000) * 10_594
    );
    let before = local.run(0, true).unwrap();
    assert_ne!(before.failed & 1, 0);
    let relaxed = local.run(1, true).unwrap();
    assert_eq!(relaxed.failed & 1, 0);
    assert_ne!(relaxed.failed, 0);
    assert_eq!(relaxed.weekly_shortfall, before.weekly_shortfall);
    let remote = Model::build(
        &p,
        &base,
        &fast,
        plan::Design {
            authority: Authority::Deposit,
            ..d
        },
    )
    .unwrap();
    assert!(remote.ordered_ns_per_s > hypothetical.ordered_ns_per_s);
    assert!(remote.cost_pool_bytes > hypothetical.cost_pool_bytes);
    let cells = Model::build(
        &p,
        &base,
        &fast,
        plan::Design {
            authority: Authority::Cells,
            ..d
        },
    )
    .unwrap();
    assert_ne!(cells.ordered_ns_per_s, hypothetical.ordered_ns_per_s);
}

#[test]
fn dispersed_work_changes_both_amplification_and_stocks() {
    let (p, base, grid) = Plan::parse(RAW, SOURCES).unwrap();
    let case = p.scenarios.iter().find(|s| s.id == "dispersed").unwrap();
    let d = grid[0];
    let coarse = Model::build(&p, &base, case, d).unwrap();
    let fine = Model::build(
        &p,
        &base,
        case,
        plan::Design {
            repair: Repair::Unit,
            ..d
        },
    )
    .unwrap();
    assert!(coarse.cost_pool_bytes > fine.cost_pool_bytes);
    assert!(fine.memory_bytes > coarse.memory_bytes);
    assert!(coarse.private_slots_bytes > fine.private_slots_bytes);
    assert_eq!(coarse.phases[1].due_bytes, 450_000_000_000);
    assert_eq!(coarse.payload_growth_bytes, 259_200_000_000_000);
    assert!(coarse.phases[0].search_per_s > coarse.phases[1].search_per_s);
    assert!(coarse.phases[0].audit_pool_per_s > 0);
    let mut eligible = 0;
    for priority in [Priority::Foreground, Priority::Recovery] {
        let m = Model::build(&p, &base, case, plan::Design { priority, ..d }).unwrap();
        let out = m.run(0, true).unwrap();
        audit::verify(&m, &out).unwrap();
        assert!(out.weekly_shortfall > 0);
        let fits = search::relief(&m, &out).unwrap();
        assert_eq!(fits & 1, 0);
        assert_ne!(fits & (1 << 63), 0);
        eligible += search::minimal(fits).len();
    }
    assert!(eligible >= 2);
}

#[test]
fn inclusion_minimal_relief_is_not_just_the_shortest_mask() {
    let bits = (1 << 1) | (1 << 6) | (1 << 7) | (1 << 9);
    assert_eq!(search::minimal(bits), vec![1, 6]);
    assert_eq!(search::minimal(bits | 1), vec![0]);
    assert!(search::minimal(0).is_empty());
}

#[test]
fn reproduces_report_and_rejects_rehashed_winner_and_history_substitution() {
    let plan = serde_json::to_vec(&small()).unwrap();
    let history = bundled().unwrap();
    let result = review(&plan, SOURCES, &history).unwrap();
    assert_eq!(result["cells"], 96);
    assert_eq!(result["joint_model_survivors"], 0);
    assert_eq!(
        result["unverified_mandatory_checks"]
            .as_array()
            .unwrap()
            .len(),
        49
    );
    let bytes = serde_json::to_vec(&result).unwrap();
    let pin = sha256_hex(&bytes);
    assert_eq!(
        verify(&plan, SOURCES, &history, &bytes, &pin).unwrap(),
        result
    );
    assert!(verify(&plan, SOURCES, &[], &bytes, &pin).is_err());
    let mut other = result;
    other["rows"][0]["joint_model_fit"] = json!(true);
    let tampered = serde_json::to_vec(&other).unwrap();
    assert!(verify(&plan, SOURCES, &history, &tampered, &pin).is_err());
    assert!(verify(&plan, SOURCES, &history, &tampered, &sha256_hex(&tampered)).is_err());
}

#[test]
fn trace_replays_every_intervention_and_never_promotes() {
    let p = serde_json::to_vec(&small()).unwrap();
    let id = "indexed-three-run-borrow-4-group-foreground";
    let detail = explain(&p, SOURCES, &[], id, "local-floor").unwrap();
    assert_eq!(
        detail["observed_model"]["phases"].as_array().unwrap().len(),
        4
    );
    assert_eq!(detail["diagnostic_only"].as_array().unwrap().len(), 63);
    assert_eq!(detail["diagnostic_only"][62]["remaining"], json!([]));
    assert_eq!(detail["qualification_evidence"], false);
    assert!(explain(&p, SOURCES, &[], "other", "local-floor").is_err());
    assert!(explain(&p, SOURCES, &[], id, "other").is_err());
}
