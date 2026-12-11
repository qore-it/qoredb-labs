use std::collections::BTreeSet;

use crate::GoalError;
use crate::retrieval_pilot::{CaseSpec, CorpusFile, Split, core_digest, validate_corpus};

use super::GateCheck;

pub struct OverlapReport {
    pub checks: Vec<GateCheck>,
}

impl OverlapReport {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }
}

/// Prespecified structural audit: prior-fixture core overlap, core uniqueness,
/// gold-phrase substring control, and the declared split balance.
pub fn audit_overlap(
    cases: &[CaseSpec],
    prior_cases: &[CaseSpec],
    corpus: &CorpusFile,
) -> Result<OverlapReport, GoalError> {
    validate_corpus(corpus)?;
    let mut checks = Vec::new();
    let mut cores = BTreeSet::new();
    let mut duplicates = Vec::new();
    let mut case_cores = Vec::with_capacity(cases.len());
    for case in cases {
        let core = core_digest(case)?;
        if !cores.insert(core.clone()) {
            duplicates.push(case.case_id.clone());
        }
        case_cores.push(core);
    }
    checks.push(check(
        "case_cores_unique",
        duplicates.is_empty(),
        format!("duplicate cores: {duplicates:?}"),
    ));
    let prior: BTreeSet<String> = prior_cases
        .iter()
        .map(core_digest)
        .collect::<Result<_, _>>()?;
    let reused: Vec<&str> = cases
        .iter()
        .zip(&case_cores)
        .filter(|(_, core)| prior.contains(*core))
        .map(|(case, _)| case.case_id.as_str())
        .collect();
    checks.push(check(
        "prior_core_disjoint",
        reused.is_empty(),
        format!("reused prior cores: {reused:?}"),
    ));
    let mut leaks = Vec::new();
    for case in cases {
        let scenario = serde_json::to_string(&case.scenario).map_err(GoalError::from)?;
        let public = format!("{scenario}\n{}", case.query);
        if public.contains(&case.gold_phrase) {
            leaks.push(format!(
                "case {} input contains its gold phrase",
                case.case_id
            ));
        }
        for doc in &corpus.docs {
            if doc.title.contains(&case.gold_phrase) || doc.text.contains(&case.gold_phrase) {
                leaks.push(format!(
                    "doc {} contains the gold phrase for {}",
                    doc.doc_id, case.case_id
                ));
            }
        }
    }
    checks.push(check(
        "no_gold_phrase_leak",
        leaks.is_empty(),
        leaks.join("; "),
    ));
    let holdout_qoredb = count(cases, Split::Holdout, "qoredb");
    let holdout_scheduling = count(cases, Split::Holdout, "scheduling");
    let train_qoredb = count(cases, Split::Train, "qoredb");
    let train_scheduling = count(cases, Split::Train, "scheduling");
    checks.push(check(
        "holdout_balance",
        holdout_qoredb == 12 && holdout_scheduling == 12,
        format!("holdout qoredb {holdout_qoredb}, scheduling {holdout_scheduling}"),
    ));
    checks.push(check(
        "training_minimum",
        train_qoredb + train_scheduling >= 18 && train_qoredb > 0 && train_scheduling > 0,
        format!("training qoredb {train_qoredb}, scheduling {train_scheduling}"),
    ));
    Ok(OverlapReport { checks })
}

fn count(cases: &[CaseSpec], split: Split, domain: &str) -> usize {
    cases
        .iter()
        .filter(|case| case.split == split && case.domain == domain)
        .count()
}

fn check(name: &str, passed: bool, detail: String) -> GateCheck {
    GateCheck {
        name: name.into(),
        passed,
        detail,
    }
}
