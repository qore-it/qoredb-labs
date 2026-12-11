//! Cross-repeat cell summaries and descriptive ranks.

use std::collections::BTreeMap;

use qoredb::RecoveryMode;
use serde_json::{Value, json};

use crate::mixed_study::cell_name;
use crate::mixed_study::options::Options;
use crate::mixed_study::runner::CellRun;

pub(super) fn summarize(cells: &[CellRun], options: &Options) -> Value {
    let names = [
        cell_name(RecoveryMode::Scan, false),
        cell_name(RecoveryMode::Scan, true),
        cell_name(RecoveryMode::AllocatorSnapshot, false),
        cell_name(RecoveryMode::AllocatorSnapshot, true),
    ];
    let mut groups = serde_json::Map::new();
    let mut medians: BTreeMap<String, Option<f64>> = BTreeMap::new();
    for name in &names {
        let matching: Vec<&CellRun> = cells
            .iter()
            .filter(|cell| cell.value["name"] == Value::String(name.clone()))
            .collect();
        let eligible: Vec<&CellRun> = matching
            .iter()
            .copied()
            .filter(|cell| cell.eligible)
            .collect();
        let throughputs: Vec<f64> = eligible.iter().filter_map(|cell| cell.throughput).collect();
        let median = median_f64(&throughputs);
        medians.insert(name.clone(), median);
        groups.insert(
            name.clone(),
            json!({
                "runs": matching.len(),
                "eligible_runs": eligible.len(),
                "median_throughput_ops_per_service_second": median,
                "median_p99_paced_completion_ns": median_u64(
                    &eligible.iter().filter_map(|cell| cell.p99_completion_ns).collect::<Vec<_>>()
                ),
                "median_refused_overflow": median_u64(
                    &eligible.iter().map(|cell| cell.refusals).collect::<Vec<_>>()
                ),
                "goals_met_all_runs": matching.iter().all(|cell| cell.goals_met),
                "correctness_all_runs": matching.iter().all(|cell| cell.correctness_ok),
            }),
        );
    }
    let ranks = [
        (
            "scan_vs_allocator_snapshot_maintenance_off",
            names[0].clone(),
            names[2].clone(),
        ),
        (
            "scan_vs_allocator_snapshot_maintenance_on",
            names[1].clone(),
            names[3].clone(),
        ),
        (
            "maintenance_off_vs_on_scan",
            names[0].clone(),
            names[1].clone(),
        ),
        (
            "maintenance_off_vs_on_allocator_snapshot",
            names[2].clone(),
            names[3].clone(),
        ),
    ];
    let mut rank_values = serde_json::Map::new();
    for (label, left, right) in ranks {
        let left_all: Vec<&CellRun> = cells
            .iter()
            .filter(|cell| cell.value["name"] == Value::String(left.clone()))
            .collect();
        let right_all: Vec<&CellRun> = cells
            .iter()
            .filter(|cell| cell.value["name"] == Value::String(right.clone()))
            .collect();
        let full_pairs = left_all.len() == right_all.len()
            && left_all.len() == options.repeats as usize
            && left_all.iter().all(|cell| cell.eligible)
            && right_all.iter().all(|cell| cell.eligible);
        let (winner, reason) = if !full_pairs {
            (
                Value::Null,
                Some(
                    "not every repeat pair passed correctness, accounting, goals and bounds"
                        .to_string(),
                ),
            )
        } else {
            match (
                medians.get(&left).copied().flatten(),
                medians.get(&right).copied().flatten(),
            ) {
                (Some(a), Some(b)) if a > b => (json!(left), None),
                (Some(a), Some(b)) if b > a => (json!(right), None),
                (Some(_), Some(_)) => (json!("tie"), None),
                _ => (
                    Value::Null,
                    Some("throughput was not measurable".to_string()),
                ),
            }
        };
        rank_values.insert(label.into(), json!({
            "left": left,
            "right": right,
            "winner": winner,
            "basis": "median completed client operations per owner service second across eligible repeats; maintenance service is in the denominator",
            "descriptive_only": true,
            "withheld_reason": reason,
        }));
    }
    json!({
        "cells": Value::Object(groups),
        "ranks": Value::Object(rank_values),
        "claim": "none",
    })
}

fn median_f64(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Some(sorted[sorted.len() / 2])
}

fn median_u64(values: &[u64]) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    Some(sorted[sorted.len() / 2])
}
