use super::eval;
use super::model::{self, ARMS, LOCAL, TABLE_BYTES, VOTES};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Stats {
    pub groups: usize,
    pub thresholds: usize,
    pub nulls: usize,
    pub joint_total: usize,
    pub cpu_bound: usize,
    pub admitted: bool,
}

pub(crate) fn validate(
    report: &Value,
    layout: &Value,
    cold_fits: &BTreeMap<u64, bool>,
) -> Result<Stats, String> {
    if report["schema"] != "qoredb-goals/address-space/v1" {
        return Err("address schema".into());
    }
    let expected_grid = model::grid_points();
    let grid = report["grid"].as_array().ok_or("missing grid")?;
    if grid.len() != 144 {
        return Err("grid length".into());
    }
    for (i, (actual, point)) in grid.iter().zip(&expected_grid).enumerate() {
        if actual != &json!(point.tuple()) {
            return Err(format!("grid cell {i}"));
        }
    }
    if report["votes"] != json!(VOTES) || report["local"] != json!(LOCAL) {
        return Err("votes or local menu".into());
    }
    let data = model::parse_layout(layout)?;
    let raw_groups = report["groups"].as_array().ok_or("missing groups")?;
    if raw_groups.len() != 24 {
        return Err("group count".into());
    }
    let mut seen: BTreeMap<(String, u64, bool), &Value> = BTreeMap::new();
    for group in raw_groups {
        let arm = group["arm"].as_str().ok_or("missing arm")?;
        if !ARMS.contains(&arm) {
            return Err("unknown arm".into());
        }
        let g = group["g"].as_u64().ok_or("missing g")?;
        if !matches!(g, 50 | 100) {
            return Err("unknown link rate".into());
        }
        let pending = group["pending"].as_bool().ok_or("missing pending")?;
        if group["cold_fit"].as_bool().is_none()
            || !group["limits"].is_array()
            || !group["joint"].is_array()
        {
            return Err("missing group field".into());
        }
        let keys: BTreeSet<&str> = group
            .as_object()
            .ok_or("group not an object")?
            .keys()
            .map(String::as_str)
            .collect();
        let want: BTreeSet<&str> = ["arm", "g", "pending", "cold_fit", "limits", "joint"]
            .into_iter()
            .collect();
        if keys != want {
            return Err("unexpected group fields".into());
        }
        if seen.insert((arm.to_string(), g, pending), group).is_some() {
            return Err("duplicate group".into());
        }
    }
    if seen.len() != 24 {
        return Err("incomplete groups".into());
    }
    if 8 * TABLE_BYTES > 262_144 {
        return Err("eight tables exceed scratch".into());
    }
    let mut thresholds = 0usize;
    let mut nulls = 0usize;
    let mut joint_total = 0usize;
    let mut cpu_bound = 0usize;
    let mut admitted = false;
    for arm in ARMS {
        for g in [50u64, 100] {
            for pending in [false, true] {
                let group = seen
                    .get(&(arm.to_string(), g, pending))
                    .ok_or("missing expected group")?;
                let cold_fit = *cold_fits.get(&g).ok_or("missing cold fit")?;
                if group["cold_fit"].as_bool() != Some(cold_fit) {
                    return Err("group cold fit".into());
                }
                let case = data.cases.get(&(g, pending)).ok_or("missing case")?;
                let early = model::adjust_rows(&case.early, arm)?;
                let late = model::adjust_rows(&case.late, arm)?;
                let mut limits = Vec::with_capacity(432);
                let mut joint = [[0u64; 4]; 3];
                for point in &case.points {
                    for (vi, vote) in VOTES.into_iter().enumerate() {
                        let e = eval::evaluate(&early, *point, vote)?;
                        let l = eval::evaluate(&late, *point, vote)?;
                        thresholds += 2;
                        if e.max.is_none() {
                            nulls += 1;
                        }
                        if l.max.is_none() {
                            nulls += 1;
                        }
                        if e.cpu_binding {
                            cpu_bound += 1;
                        }
                        if l.cpu_binding {
                            cpu_bound += 1;
                        }
                        limits.push(json!([e.max, l.max]));
                        for li in 0..LOCAL.len() {
                            if cold_fit && e.fits[li] && l.fits[li] {
                                let spare =
                                    eval::extra_bytes(&early, &late, *point, vote, LOCAL[li])?;
                                let survivors = report["summary"]["survivors"]
                                    .as_array()
                                    .ok_or("survivors")?;
                                if survivors
                                    .iter()
                                    .filter(|s| {
                                        s["arm"] == arm
                                            && s["g"] == g
                                            && s["pending"] == pending
                                            && s["vote_ns"] == vote
                                            && s["local_ns"] == LOCAL[li]
                                            && s["grid"] == json!(point.tuple())
                                            && s["limit_ns"] == json!(e.max.min(l.max))
                                            && s["binding"]["extra_bytes"] == spare
                                    })
                                    .count()
                                    != 1
                                {
                                    return Err(
                                        "wrong byte margin, missing or duplicate survivor".into()
                                    );
                                }
                                joint[vi][li] += 1;
                                joint_total += 1;
                            }
                        }
                    }
                }
                let actual_limits = group["limits"].as_array().ok_or("limits")?;
                if actual_limits.len() != 432 {
                    return Err("limits length".into());
                }
                for (index, (actual, want)) in actual_limits.iter().zip(&limits).enumerate() {
                    if actual != want {
                        return Err(format!("limit {arm} {g} {pending} {index}"));
                    }
                }
                if group["joint"] != json!(joint) {
                    return Err(format!("joint {arm} {g} {pending}"));
                }
                if !cold_fit && joint.iter().flatten().any(|&n| n > 0) {
                    return Err("joint credited cold failure".into());
                }
                if arm == "fields" && !pending && cold_fit && joint.iter().flatten().any(|&n| n > 0)
                {
                    admitted = true;
                }
            }
        }
    }
    if thresholds != 20_736 {
        return Err("threshold cardinality".into());
    }
    let summary = report.get("summary").ok_or("missing summary")?;
    if summary["admitted"].as_bool() != Some(admitted) {
        return Err("summary admitted".into());
    }
    if summary["thresholds"].as_u64() != Some(thresholds as u64) {
        return Err("summary thresholds".into());
    }
    if summary["survivors"].as_array().map(Vec::len) != Some(joint_total) {
        return Err("summary survivor count".into());
    }
    if report["table_reserve"].as_u64() != Some(8 * TABLE_BYTES) {
        return Err("table reserve".into());
    }
    Ok(Stats {
        groups: 24,
        thresholds,
        nulls,
        joint_total,
        cpu_bound,
        admitted,
    })
}
