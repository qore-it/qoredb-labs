//! Finite controls for Lintel: exhaustive small cooperating-owner layer histories.

#[path = "lintel_finite/histories.rs"]
mod histories;
#[path = "lintel_finite/model.rs"]
mod model;
#[path = "lintel_finite/owner.rs"]
mod owner;

use serde_json::{Value, json};

pub fn verify() -> Value {
    let report = histories::report();
    assert_eq!(report["all_checks"], Value::Bool(true));
    let rows = report["cases"].clone();
    let case_count = rows.as_array().map_or(0, Vec::len);
    json!({
        "model": "b=3,d=1 independent Pitch owners with short full seeds, descending singleton openings, layered noninitial minima and independent minimum locations",
        "case_count": case_count,
        "cases": rows,
        "totals": report["totals"].clone(),
        "all_checks": true,
        "limits": [
            "finite constructed controls only; not a production engine, scale model, price, hardware timing, qualification, promotion or deployment evidence",
            "b=3,d=1 with two full seed leaves and one or two descending singleton openings per owner; each issued minimum has exactly two constructed locations",
            "owner permutations are independent per layer over fixed contiguous reserved ordinal positions; seed order, opening order and initial leaf minima stay fixed",
            "next-week right-tie carries use fixed fresh names; no claim is made outside these constructed small histories"
        ]
    })
}
