use super::super::{
    evidence::{array, text},
    fail,
};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(in crate::converge_cli::deploy) fn control_mapping(
    review: &Value,
    arm: &str,
    controls: &[String],
) -> Result<Value, GoalError> {
    let rows = array(&review["rows"], "candidate inventory")?;
    let scenarios = array(&review["scenarios"], "scenario inventory")?;
    let mut mapped = BTreeMap::new();
    for id in controls {
        let row = rows
            .iter()
            .find(|v| v["id"] == id.as_str())
            .ok_or_else(|| fail("unknown modeled candidate"))?;
        let serving = text(&row["design"]["serving"], "serving mechanism")?;
        let projection = match (arm, serving) {
            ("Native", "run" | "scan") => "primary serving without a secondary",
            ("Renewable", "side" | "twin") => "additional derived serving with rule-based renewal",
            ("Learned", "side" | "twin") => {
                "the same projection with learned physical policy and rollback"
            }
            _ => return Err(fail("modeled control cannot be projected onto this arm")),
        };
        let mut cases = vec![];
        for scenario in scenarios {
            if array(&scenario["pareto"], "pareto")?
                .iter()
                .any(|v| v == id.as_str())
            {
                cases.push(text(&scenario["scenario"]["id"], "scenario id")?);
            }
        }
        if cases.is_empty() {
            return Err(fail("candidate never survived a scenario frontier"));
        }
        mapped.insert(
            id,
            json!({"scenarios":cases,"projection":projection,"serving":serving}),
        );
    }
    Ok(
        json!({"kind":"executable_mechanism_projection_only","qualified":false,
        "candidate_implemented":false,"mappings":mapped,
        "untested":["authority","placement","physical layout","scope coverage","repair scheduling","scale"]}),
    )
}

pub(super) fn arm_gaps(arm: &str, empty: bool) -> Vec<&'static str> {
    let mut gaps = vec![
        "synthetic_local_only",
        "energy_not_measured",
        "not_candidate_qualification",
    ];
    if arm == "Learned" {
        gaps.push("compression_savings_are_not_monetary_savings");
    }
    if empty {
        gaps.push("baseline_only_no_frontier_projection");
    }
    gaps
}
