use std::collections::BTreeMap;
use std::path::Path;

use crate::GoalError;
use crate::retrieval_pilot::{Arm, PacketManifest};

use super::{RepeatPlan, RepeatScore, SCORE_SCHEMA, UsageReceipt};

mod contract;
mod stats;

#[allow(unused_imports)]
pub(crate) use contract::{
    check_answer_set, check_step_coverage, check_unique_sessions, validate_receipt,
};
use contract::{check_binding, load_receipts};
pub use stats::{GateInput, evaluate_gate};
use stats::{
    build_cases, cost_per_success, disagreement, domain_rows, identical_noise_arm, pair_repeats,
};

pub struct ScoreInput<'a> {
    pub plan: &'a RepeatPlan,
    pub baseline_manifest: &'a PacketManifest,
    pub utility_manifest: &'a PacketManifest,
    pub baseline_reference: &'a [u8],
    pub utility_reference: &'a [u8],
    pub lab: &'a Path,
}

struct ReceiptData {
    receipt: UsageReceipt,
    accepted: BTreeMap<String, bool>,
    answers: BTreeMap<String, String>,
}

type ReceiptMap = BTreeMap<usize, ReceiptData>;

pub fn score(input: &ScoreInput<'_>) -> Result<RepeatScore, GoalError> {
    check_binding(input)?;
    let (baseline, utility) = load_receipts(input)?;
    let cases = build_cases(input, &baseline, &utility)?;
    let repeats = pair_repeats(input, &baseline, &utility, &cases);
    let per_domain = domain_rows(&cases, input.plan.repeats);
    let baseline_disagreement = disagreement(&cases, &baseline, false);
    let utility_disagreement = disagreement(&cases, &utility, true);
    let identical_noise = identical_noise_arm(&repeats, Arm::Baseline)
        .max(identical_noise_arm(&repeats, Arm::Utility));
    let pooled_changed_gain: i64 = repeats.iter().map(|pair| pair.changed_gain).sum();
    let cost_per_success = cost_per_success(&baseline, &utility, &cases);
    let gate = evaluate_gate(GateInput {
        repeats: &repeats,
        per_domain: &per_domain,
        pooled_changed_gain,
        identical_noise,
        cost_per_success: &cost_per_success,
        contract_ok: true,
    });
    Ok(RepeatScore {
        schema: SCORE_SCHEMA.into(),
        task: input.plan.task.clone(),
        case_count: cases.len() as u64,
        changed_cases: cases.iter().filter(|case| case.changed).count() as u64,
        identical_cases: cases.iter().filter(|case| !case.changed).count() as u64,
        repeats,
        per_domain,
        baseline_disagreement,
        utility_disagreement,
        identical_noise,
        pooled_changed_gain,
        cost_per_success,
        gate,
        claim: "Descriptive four-repeat paired comparison under one pinned responder. No significance, seed, isolation or bill-reconciliation claim; identical-packet cases are noise, not retrieval efficacy."
            .into(),
        limitations: limitations(),
    })
}

fn limitations() -> Vec<String> {
    vec![
        "Four repeats per arm are a bounded sample, not a significance test; provider sampling is not seeded."
            .into(),
        "Identical-packet cases measure responder noise and are never credited to the selector."
            .into(),
        "The installed transport exposes no enforceable max-output parameter; equal visible bytes, a pinned model/variant and a post-hoc output ceiling are used instead."
            .into(),
        "Reported cost and tokens are provider telemetry, not a bill reconciliation or a proof of equal inference."
            .into(),
        "Co-retrieval couples the four selected notes to one case outcome; utility is a set-level signal, not a per-note cause."
            .into(),
    ]
}

/// Serialize a score report next to its inputs.
pub fn write_score(path: &Path, score: &RepeatScore) -> Result<(), GoalError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(score)?)?;
    Ok(())
}
