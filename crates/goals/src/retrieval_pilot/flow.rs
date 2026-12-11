use std::collections::BTreeMap;

use crate::GoalError;
use crate::canonical::digest_of;
use crate::evidence::Evidence;
use crate::retrieval_pilot::MemoryDoc;
use crate::retrieval_pilot::types::{
    Arm, ArmScore, Breakdown, DocUtility, OUTCOMES_SCHEMA, OutcomeRow, PacketManifest, Paired,
    SCORE_SCHEMA, ScoreInputs, ScoreReport, Split, TrainingOutcomes, UTILITY_SCHEMA, UtilityIndex,
    UtilitySource,
};

pub fn outcomes_from_evidence(
    manifest: &PacketManifest,
    evidence: &Evidence,
    evidence_digest: &str,
) -> Result<TrainingOutcomes, GoalError> {
    if manifest.arm != Arm::Baseline || manifest.split != Split::Train {
        return Err(GoalError::Invalid(
            "training outcomes require the baseline arm on the train split".into(),
        ));
    }
    if evidence.task != manifest.task {
        return Err(GoalError::Invalid(
            "evidence task does not match the training manifest".into(),
        ));
    }
    let labels: BTreeMap<&str, &str> = evidence
        .labels
        .iter()
        .map(|label| (label.case_digest.as_str(), label.label.as_str()))
        .collect();
    if labels.len() != manifest.cases.len() || evidence.labels.len() != manifest.cases.len() {
        return Err(GoalError::Invalid(
            "evidence labels do not cover exactly the training manifest cases".into(),
        ));
    }
    let mut rows = Vec::with_capacity(manifest.cases.len());
    for case in &manifest.cases {
        let label = labels.get(case.input_sha256.as_str()).ok_or_else(|| {
            GoalError::Invalid(format!("no evidence label for case {}", case.case_id))
        })?;
        let accepted = match *label {
            "accepted" => true,
            "rejected" => false,
            other => {
                return Err(GoalError::Invalid(format!(
                    "unexpected label {other} for case {}",
                    case.case_id
                )));
            }
        };
        rows.push(OutcomeRow {
            case_id: case.case_id.clone(),
            input_sha256: case.input_sha256.clone(),
            accepted,
            retrieved_doc_ids: case.retrieved_doc_ids.clone(),
        });
    }
    let manifest_digest = digest_of(manifest).map_err(GoalError::from)?;
    Ok(TrainingOutcomes {
        schema: OUTCOMES_SCHEMA.into(),
        manifest_digest,
        evidence_digest: evidence_digest.to_string(),
        cases: rows,
    })
}

pub fn utility_from_outcomes(
    outcomes: &TrainingOutcomes,
    docs: &[MemoryDoc],
    weight: f64,
) -> Result<UtilityIndex, GoalError> {
    if outcomes.schema != OUTCOMES_SCHEMA {
        return Err(GoalError::Invalid(format!(
            "outcomes schema must be {OUTCOMES_SCHEMA}"
        )));
    }
    if outcomes.cases.is_empty() {
        return Err(GoalError::Invalid("outcomes file has no cases".into()));
    }
    if !weight.is_finite() || weight <= 0.0 {
        return Err(GoalError::Invalid(
            "utility weight must be finite and positive".into(),
        ));
    }
    let mut counts = BTreeMap::<&str, (u64, u64)>::new();
    let mut seen = std::collections::BTreeSet::new();
    let known: std::collections::BTreeSet<&str> =
        docs.iter().map(|doc| doc.doc_id.as_str()).collect();
    for case in &outcomes.cases {
        if !seen.insert(case.case_id.as_str()) {
            return Err(GoalError::Invalid(format!(
                "duplicate outcome case_id {}",
                case.case_id
            )));
        }
        for doc_id in &case.retrieved_doc_ids {
            if !known.contains(doc_id.as_str()) {
                return Err(GoalError::Invalid(format!(
                    "outcome case {} references unknown doc {doc_id}",
                    case.case_id
                )));
            }
            let entry = counts.entry(doc_id.as_str()).or_insert((0, 0));
            entry.0 += 1;
            if case.accepted {
                entry.1 += 1;
            }
        }
    }
    let mut ids: std::collections::BTreeSet<&str> = known.clone();
    ids.extend(counts.keys().copied());
    let mut rows = Vec::with_capacity(ids.len());
    for doc_id in ids {
        let (exposures, accepted) = counts.get(doc_id).copied().unwrap_or((0, 0));
        let utility = (accepted as f64 + 1.0) / (exposures as f64 + 2.0);
        rows.push(DocUtility {
            doc_id: doc_id.to_string(),
            exposures,
            accepted,
            utility,
        });
    }
    let mut index = UtilityIndex {
        schema: UTILITY_SCHEMA.into(),
        formula: "laplace-acceptance-rate".into(),
        utility_weight: weight,
        source: UtilitySource {
            outcomes_manifest_digest: outcomes.manifest_digest.clone(),
            outcomes_evidence_digest: outcomes.evidence_digest.clone(),
        },
        docs: rows,
        digest: String::new(),
    };
    index.digest = crate::retrieval_pilot::utility_digest(&index)?;
    Ok(index)
}

pub fn score_arms(
    baseline: &PacketManifest,
    baseline_evidence: &Evidence,
    baseline_evidence_digest: &str,
    utility: &PacketManifest,
    utility_evidence: &Evidence,
    utility_evidence_digest: &str,
) -> Result<ScoreReport, GoalError> {
    if baseline.arm != Arm::Baseline || utility.arm != Arm::Utility {
        return Err(GoalError::Invalid(
            "score requires baseline and utility manifests in that order".into(),
        ));
    }
    if baseline.split != Split::Holdout || utility.split != Split::Holdout {
        return Err(GoalError::Invalid(
            "score requires the holdout split for both arms".into(),
        ));
    }
    if baseline.cases_digest != utility.cases_digest
        || baseline.corpus_digest != utility.corpus_digest
        || baseline.answers_digest != utility.answers_digest
        || baseline.task != utility.task
        || baseline.cases.len() != utility.cases.len()
        || baseline
            .cases
            .iter()
            .zip(&utility.cases)
            .any(|(left, right)| {
                left.case_id != right.case_id
                    || left.core_digest != right.core_digest
                    || left.domain != right.domain
                    || left.family != right.family
            })
    {
        return Err(GoalError::Invalid(
            "score requires identical task, ordered case IDs and core digests".into(),
        ));
    }
    if baseline.retrieval.k != utility.retrieval.k
        || baseline.retrieval.slot_bytes != utility.retrieval.slot_bytes
        || baseline.budgets.instructions_digest != utility.budgets.instructions_digest
    {
        return Err(GoalError::Invalid(
            "score requires equal retrieval count and slot budget".into(),
        ));
    }
    if baseline.budgets.packet_bytes_by_case.len() != baseline.cases.len()
        || utility.budgets.packet_bytes_by_case.len() != utility.cases.len()
        || baseline
            .budgets
            .packet_bytes_by_case
            .iter()
            .zip(&utility.budgets.packet_bytes_by_case)
            .any(|(left, right)| {
                left.case_id != right.case_id || left.input_bytes != right.input_bytes
            })
    {
        return Err(GoalError::Invalid(
            "score requires equal per-case packet bytes".into(),
        ));
    }
    let baseline_labels = label_map(baseline_evidence, baseline)?;
    let utility_labels = label_map(utility_evidence, utility)?;
    let mut baseline_accepted = 0u64;
    let mut utility_accepted = 0u64;
    let mut both = 0u64;
    let mut baseline_only = 0u64;
    let mut utility_only = 0u64;
    let mut neither = 0u64;
    let mut per_domain = BTreeMap::<String, (u64, u64, u64)>::new();
    let mut per_family = BTreeMap::<String, (u64, u64, u64)>::new();
    for (case, counterpart) in baseline.cases.iter().zip(&utility.cases) {
        let baseline_ok = *baseline_labels
            .get(case.input_sha256.as_str())
            .ok_or_else(|| {
                GoalError::Invalid(format!("baseline evidence missing case {}", case.case_id))
            })?;
        let utility_ok = *utility_labels
            .get(counterpart.input_sha256.as_str())
            .ok_or_else(|| {
                GoalError::Invalid(format!("utility evidence missing case {}", case.case_id))
            })?;
        baseline_accepted += u64::from(baseline_ok);
        utility_accepted += u64::from(utility_ok);
        match (baseline_ok, utility_ok) {
            (true, true) => both += 1,
            (true, false) => baseline_only += 1,
            (false, true) => utility_only += 1,
            (false, false) => neither += 1,
        }
        for (map, key) in [
            (&mut per_domain, case.domain.clone()),
            (&mut per_family, case.family.clone()),
        ] {
            let entry = map.entry(key).or_insert((0, 0, 0));
            entry.0 += 1;
            entry.1 += u64::from(baseline_ok);
            entry.2 += u64::from(utility_ok);
        }
    }
    let attempted = baseline.cases.len() as u64;
    let baseline_score = ArmScore {
        attempted,
        accepted: baseline_accepted,
        rate: rate(baseline_accepted, attempted),
        per_domain: breakdown(&per_domain, Arm::Baseline),
        per_family: breakdown(&per_family, Arm::Baseline),
    };
    let utility_score = ArmScore {
        attempted,
        accepted: utility_accepted,
        rate: rate(utility_accepted, attempted),
        per_domain: breakdown(&per_domain, Arm::Utility),
        per_family: breakdown(&per_family, Arm::Utility),
    };
    Ok(ScoreReport {
        schema: SCORE_SCHEMA.into(),
        task: baseline.task.clone(),
        case_count: attempted,
        baseline: baseline_score,
        utility: utility_score,
        paired: Paired {
            both_accepted: both,
            baseline_only,
            utility_only,
            neither,
            utility_wins: utility_only,
            baseline_wins: baseline_only,
            ties: both + neither,
            delta: utility_accepted as i64 - baseline_accepted as i64,
        },
        inputs: ScoreInputs {
            baseline_manifest_digest: digest_of(baseline).map_err(GoalError::from)?,
            baseline_evidence_digest: baseline_evidence_digest.to_string(),
            utility_manifest_digest: digest_of(utility).map_err(GoalError::from)?,
            utility_evidence_digest: utility_evidence_digest.to_string(),
        },
        claim: "Descriptive paired comparison of one operator-run responder per arm. No significance, seed, token, dollar or isolation claim."
            .into(),
        limitations: vec![
            "Both arms share case IDs but have different input bytes, so they cannot share one freshness archive."
                .into(),
            "One run per arm is not repeated sampling; a later run can differ.".into(),
            "The utility index is frozen from checked training outcomes only; it is not refit on holdouts."
                .into(),
            "Missing or null answers count as rejected under the exact verifier.".into(),
        ],
    })
}

fn label_map<'a>(
    evidence: &'a Evidence,
    manifest: &PacketManifest,
) -> Result<BTreeMap<&'a str, bool>, GoalError> {
    if evidence.task != manifest.task {
        return Err(GoalError::Invalid(
            "evidence task does not match its manifest".into(),
        ));
    }
    let issues = evidence.label_audit_issues();
    if !issues.is_empty() {
        return Err(GoalError::Invalid(format!(
            "replay label audit failed: {}",
            issues.join("; ")
        )));
    }
    let mut accepted_map = BTreeMap::new();
    for label in &evidence.labels {
        let accepted = match label.label.as_str() {
            "accepted" => true,
            "rejected" => false,
            other => {
                return Err(GoalError::Invalid(format!(
                    "unexpected evidence label {other}"
                )));
            }
        };
        if accepted_map
            .insert(label.case_digest.as_str(), accepted)
            .is_some()
        {
            return Err(GoalError::Invalid("duplicate evidence label".into()));
        }
    }
    if accepted_map.len() != manifest.cases.len() {
        return Err(GoalError::Invalid(
            "evidence labels do not cover exactly the manifest cases".into(),
        ));
    }
    for case in &manifest.cases {
        if !accepted_map.contains_key(case.input_sha256.as_str()) {
            return Err(GoalError::Invalid(format!(
                "evidence missing label for case {}",
                case.case_id
            )));
        }
    }
    Ok(accepted_map)
}

fn rate(accepted: u64, attempted: u64) -> f64 {
    if attempted == 0 {
        0.0
    } else {
        accepted as f64 / attempted as f64
    }
}

fn breakdown(map: &BTreeMap<String, (u64, u64, u64)>, arm: Arm) -> Vec<Breakdown> {
    map.iter()
        .map(|(key, counts)| {
            let accepted = match arm {
                Arm::Baseline => counts.1,
                Arm::Utility => counts.2,
            };
            Breakdown {
                key: key.clone(),
                attempted: counts.0,
                accepted,
            }
        })
        .collect()
}

pub fn context_for(
    reference_bytes: &[u8],
    run_id: &str,
    candidate: crate::replay::CandidateIdentity,
    nomination_id: Option<String>,
    cost_micro_usd: u64,
) -> Result<crate::replay::ReplayContext, GoalError> {
    crate::retrieval_pilot::build_context(
        reference_bytes,
        run_id,
        candidate,
        nomination_id,
        cost_micro_usd,
    )
}
