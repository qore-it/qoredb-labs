use std::collections::BTreeMap;

use crate::GoalError;
use crate::retrieval_pilot::Arm;

use super::super::{
    ArmRepeat, CaseScore, CostPerSuccess, Disagreement, DomainRow, GateCheck, GateReport,
    RepeatPair,
};
use super::{ReceiptMap, ScoreInput};

pub(super) fn build_cases(
    input: &ScoreInput<'_>,
    baseline: &ReceiptMap,
    utility: &ReceiptMap,
) -> Result<Vec<CaseScore>, GoalError> {
    let mut cases = Vec::with_capacity(input.baseline_manifest.cases.len());
    for (left, right) in input
        .baseline_manifest
        .cases
        .iter()
        .zip(&input.utility_manifest.cases)
    {
        if left.case_id != right.case_id || left.core_digest != right.core_digest {
            return Err(GoalError::Invalid(
                "arm manifests disagree on case order or core digest".into(),
            ));
        }
        let mut baseline_accepted = Vec::new();
        let mut utility_accepted = Vec::new();
        for repeat in 1..=input.plan.repeats {
            baseline_accepted.push(
                *baseline
                    .get(&repeat)
                    .ok_or_else(|| GoalError::Invalid(format!("missing baseline repeat {repeat}")))?
                    .accepted
                    .get(&left.case_id)
                    .ok_or_else(|| {
                        GoalError::Invalid(format!("missing baseline label for {}", left.case_id))
                    })?,
            );
            utility_accepted.push(
                *utility
                    .get(&repeat)
                    .ok_or_else(|| GoalError::Invalid(format!("missing utility repeat {repeat}")))?
                    .accepted
                    .get(&left.case_id)
                    .ok_or_else(|| {
                        GoalError::Invalid(format!("missing utility label for {}", left.case_id))
                    })?,
            );
        }
        cases.push(CaseScore {
            case_id: left.case_id.clone(),
            domain: left.domain.clone(),
            changed: left.input_sha256 != right.input_sha256,
            baseline: baseline_accepted,
            utility: utility_accepted,
        });
    }
    Ok(cases)
}

pub(super) fn pair_repeats(
    input: &ScoreInput<'_>,
    baseline: &ReceiptMap,
    utility: &ReceiptMap,
    cases: &[CaseScore],
) -> Vec<RepeatPair> {
    let changed = cases.iter().filter(|case| case.changed).count() as u64;
    let identical = cases.len() as u64 - changed;
    (1..=input.plan.repeats)
        .map(|repeat| {
            let baseline_arm = arm_repeat(repeat, false, cases, baseline, changed, identical);
            let utility_arm = arm_repeat(repeat, true, cases, utility, changed, identical);
            RepeatPair {
                repeat,
                changed_gain: utility_arm.accepted_changed as i64
                    - baseline_arm.accepted_changed as i64,
                baseline: baseline_arm,
                utility: utility_arm,
            }
        })
        .collect()
}

fn arm_repeat(
    repeat: usize,
    utility: bool,
    cases: &[CaseScore],
    receipts: &ReceiptMap,
    changed_cases: u64,
    identical_cases: u64,
) -> ArmRepeat {
    let mut accepted = 0u64;
    let mut accepted_changed = 0u64;
    let mut accepted_identical = 0u64;
    for case in cases {
        let index = repeat - 1;
        let ok = if utility {
            case.utility[index]
        } else {
            case.baseline[index]
        };
        if ok {
            accepted += 1;
            if case.changed {
                accepted_changed += 1;
            } else {
                accepted_identical += 1;
            }
        }
    }
    let receipt = receipts.get(&repeat).expect("repeat present");
    ArmRepeat {
        repeat,
        accepted,
        accepted_changed,
        accepted_identical,
        changed_cases,
        identical_cases,
        cost_usd: receipt.receipt.cost_usd_reported,
        tokens: receipt.receipt.tokens,
    }
}

pub(super) fn domain_rows(cases: &[CaseScore], repeats: usize) -> Vec<DomainRow> {
    let mut map: BTreeMap<&str, DomainRow> = BTreeMap::new();
    for case in cases {
        let row = map.entry(case.domain.as_str()).or_insert(DomainRow {
            domain: case.domain.clone(),
            attempted: 0,
            baseline_accepted: 0,
            utility_accepted: 0,
        });
        row.attempted += repeats as u64;
        row.baseline_accepted += case.baseline.iter().filter(|value| **value).count() as u64;
        row.utility_accepted += case.utility.iter().filter(|value| **value).count() as u64;
    }
    map.into_values().collect()
}

pub(super) fn disagreement(
    cases: &[CaseScore],
    receipts: &ReceiptMap,
    utility: bool,
) -> Disagreement {
    let repeats = receipts.len();
    let mut answer_disagreement = 0u64;
    let mut acceptance_disagreement = 0u64;
    for case in cases {
        let values: Vec<bool> = if utility {
            case.utility.clone()
        } else {
            case.baseline.clone()
        };
        if values.iter().any(|value| *value != values[0]) {
            acceptance_disagreement += 1;
        }
        let answers: Vec<&String> = (1..=repeats)
            .filter_map(|repeat| receipts.get(&repeat)?.answers.get(&case.case_id))
            .collect();
        if answers.len() == repeats && answers.windows(2).any(|window| window[0] != window[1]) {
            answer_disagreement += 1;
        }
    }
    Disagreement {
        cases: cases.len() as u64,
        answer_disagreement,
        acceptance_disagreement,
    }
}

pub(super) fn identical_noise_arm(repeats: &[RepeatPair], arm: Arm) -> u64 {
    let values: Vec<u64> = repeats
        .iter()
        .map(|pair| match arm {
            Arm::Baseline => pair.baseline.accepted_identical,
            Arm::Utility => pair.utility.accepted_identical,
        })
        .collect();
    let max = values.iter().copied().max().unwrap_or(0);
    let min = values.iter().copied().min().unwrap_or(0);
    max - min
}

pub(super) fn cost_per_success(
    baseline: &ReceiptMap,
    utility: &ReceiptMap,
    cases: &[CaseScore],
) -> CostPerSuccess {
    let baseline_cost: f64 = baseline
        .values()
        .map(|row| row.receipt.cost_usd_reported)
        .sum();
    let utility_cost: f64 = utility
        .values()
        .map(|row| row.receipt.cost_usd_reported)
        .sum();
    let baseline_correct = cases
        .iter()
        .filter(|case| case.baseline.iter().all(|value| *value))
        .count() as u64;
    let utility_correct = cases
        .iter()
        .filter(|case| case.utility.iter().all(|value| *value))
        .count() as u64;
    CostPerSuccess {
        baseline_cost_usd: baseline_cost,
        utility_cost_usd: utility_cost,
        baseline_independent_correct: baseline_correct,
        utility_independent_correct: utility_correct,
        baseline: (baseline_correct > 0).then(|| baseline_cost / baseline_correct as f64),
        utility: (utility_correct > 0).then(|| utility_cost / utility_correct as f64),
    }
}

pub struct GateInput<'a> {
    pub repeats: &'a [RepeatPair],
    pub per_domain: &'a [DomainRow],
    pub pooled_changed_gain: i64,
    pub identical_noise: u64,
    pub cost_per_success: &'a CostPerSuccess,
    pub contract_ok: bool,
}

pub fn evaluate_gate(input: GateInput<'_>) -> GateReport {
    let positive = input.repeats.iter().all(|pair| pair.changed_gain > 0);
    let exceeds_noise = input.pooled_changed_gain > input.identical_noise as i64;
    let no_domain_regression = input
        .per_domain
        .iter()
        .all(|row| row.utility_accepted >= row.baseline_accepted);
    let cost_ok = match (
        input.cost_per_success.baseline,
        input.cost_per_success.utility,
    ) {
        (Some(baseline), Some(utility)) => utility <= baseline,
        _ => false,
    };
    let checks = vec![
        check(
            "contract",
            input.contract_ok,
            "matched plan, receipts and budgets",
        ),
        check(
            "changed_gain_positive_all_repeats",
            positive,
            "utility changed-packet gain is positive in every paired repeat",
        ),
        check(
            "changed_gain_exceeds_identical_noise",
            exceeds_noise,
            format!(
                "pooled changed gain {} vs identical-packet noise {}",
                input.pooled_changed_gain, input.identical_noise
            ),
        ),
        check(
            "no_domain_regression",
            no_domain_regression,
            "no domain loses pooled accepted cases",
        ),
        check(
            "cost_per_success_not_higher",
            cost_ok,
            format!(
                "baseline {:?} vs utility {:?} per independently correct case",
                input.cost_per_success.baseline, input.cost_per_success.utility
            ),
        ),
    ];
    let admissible = input.contract_ok;
    let supported = admissible && positive && exceeds_noise && no_domain_regression && cost_ok;
    GateReport {
        admissible,
        supported,
        checks,
    }
}

fn check(name: &str, passed: bool, detail: impl Into<String>) -> GateCheck {
    GateCheck {
        name: name.into(),
        passed,
        detail: detail.into(),
    }
}
