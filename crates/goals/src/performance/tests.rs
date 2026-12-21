//! Plan validation: the built-in plan, refused thresholds, and plan bytes.

pub(super) mod harness;
mod pairing;
pub(super) mod support;
mod verdicts;

use qoredb_goals::GoalError;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};

use super::plan::{self, MetricId, Mode, Plan};

fn builtin_value() -> Value {
    serde_json::from_slice(plan::BUILTIN).expect("built-in plan is JSON")
}

fn load_plan_value(value: &Value) -> Result<Plan, GoalError> {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("plan.json");
    std::fs::write(&path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
    plan::load(path.to_str()).map(|(plan, _)| plan)
}

fn metric_mut<'a>(value: &'a mut Value, id: &str) -> &'a mut Value {
    value["metrics"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|metric| metric["id"] == json!(id))
        .expect("metric is listed")
}

#[test]
fn builtin_plan_is_small_odd_and_gated_on_concurrent() {
    let (plan, artifact) = plan::load(None).expect("built-in plan is valid");
    assert!(artifact.builtin);
    assert_eq!(artifact.sha256, sha256_hex(plan::BUILTIN));
    assert_eq!(plan.repetitions % 2, 1);
    assert_eq!(plan.scenarios.len(), 2);
    assert_eq!(plan.baseline_group_size, 1);
    assert_eq!(plan.candidate_group_size, 8);
    assert_eq!(plan.gated_modes, vec![Mode::Concurrent]);
    assert_eq!(plan.metrics.len(), MetricId::ALL.len());
    let metric = |id: MetricId| {
        plan.metrics
            .iter()
            .find(|metric| metric.id == id)
            .expect("metric is planned")
    };
    assert_eq!(metric(MetricId::CommittedTxnsPerS).floor, Some(25.0));
    assert_eq!(metric(MetricId::BytesPerLogicalByte).cap, Some(8.0));
    assert_eq!(metric(MetricId::PointP95Us).noise_floor, Some(100.0));
    for scenario in &plan.scenarios {
        scenario.workload().validate().expect("workload is bounded");
    }
}

#[test]
fn plan_rejects_binary_overrides_and_unknown_fields() {
    let mut value = builtin_value();
    value["bin"] = json!("/tmp/other");
    assert!(load_plan_value(&value).is_err());
    let mut value = builtin_value();
    value["scenarios"][0]["path"] = json!("/tmp/store");
    assert!(load_plan_value(&value).is_err());
}

#[test]
fn plan_rejects_invalid_thresholds() {
    for bad in [json!(0.0), json!(21.0), json!(-1.0)] {
        let mut value = builtin_value();
        metric_mut(&mut value, "committed_txns_per_s")["tolerance_percent"] = bad;
        let error = load_plan_value(&value).expect_err("tolerance must be bounded");
        assert!(error.to_string().contains("tolerance_percent"), "{error}");
    }
    let mut value = builtin_value();
    metric_mut(&mut value, "committed_txns_per_s")["cap"] = json!(5.0);
    assert!(load_plan_value(&value).is_err());
    let mut value = builtin_value();
    metric_mut(&mut value, "recover_seconds")["floor"] = json!(1.0);
    assert!(load_plan_value(&value).is_err());
    let mut value = builtin_value();
    metric_mut(&mut value, "file_bytes")["cap"] = json!(0.0);
    assert!(load_plan_value(&value).is_err());
    let mut value = builtin_value();
    metric_mut(&mut value, "point_p95_us")["noise_floor"] = json!(-1.0);
    assert!(load_plan_value(&value).is_err());
}

#[test]
fn plan_rejects_bad_repetitions_and_group_sizes() {
    for bad in [json!(2), json!(1), json!(11)] {
        let mut value = builtin_value();
        value["repetitions"] = bad;
        assert!(load_plan_value(&value).is_err());
    }
    for bad in [json!(0), json!(9)] {
        let mut value = builtin_value();
        value["candidate_group_size"] = bad;
        assert!(load_plan_value(&value).is_err());
    }
}

#[test]
fn plan_requires_an_explicit_concurrent_gate() {
    let mut value = builtin_value();
    value["gated_modes"] = json!(["serial"]);
    let error = load_plan_value(&value).expect_err("serial-only gate is refused");
    assert!(error.to_string().contains("concurrent"), "{error}");
    let mut value = builtin_value();
    value["gated_modes"] = json!(["concurrent", "concurrent"]);
    assert!(load_plan_value(&value).is_err());
}

#[test]
fn plan_rejects_duplicate_scenarios_and_metrics() {
    let mut value = builtin_value();
    value["scenarios"][1]["name"] = value["scenarios"][0]["name"].clone();
    assert!(load_plan_value(&value).is_err());
    let mut value = builtin_value();
    value["metrics"][1]["id"] = json!("committed_txns_per_s");
    assert!(load_plan_value(&value).is_err());
    let mut value = builtin_value();
    value["metrics"].as_array_mut().unwrap().pop();
    assert!(load_plan_value(&value).is_err());
}

#[test]
fn plan_artifact_binds_the_edited_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.json");
    let mut value = builtin_value();
    value["name"] = json!("edited-plan");
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let (plan, artifact) = plan::load(path.to_str()).unwrap();
    assert!(!artifact.builtin);
    assert_eq!(plan.name, "edited-plan");
    assert_ne!(artifact.sha256, sha256_hex(plan::BUILTIN));
    assert_eq!(artifact.bytes, std::fs::metadata(&path).unwrap().len());
}
