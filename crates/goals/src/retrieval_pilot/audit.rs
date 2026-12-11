use std::collections::BTreeSet;

use crate::GoalError;
use crate::canonical::digest_of;
use crate::replay::ReplayReference;
use crate::retrieval_pilot::PilotBuild;
use crate::retrieval_pilot::core_digest;
use crate::retrieval_pilot::types::{CaseSpec, CorpusFile, PacketManifest};

#[derive(Clone, Debug, serde::Serialize)]
pub struct AuditCheck {
    pub name: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct AuditReport {
    pub checks: Vec<AuditCheck>,
    pub limitations: Vec<String>,
}

impl AuditReport {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }

    pub fn failures(&self) -> impl Iterator<Item = &AuditCheck> {
        self.checks.iter().filter(|check| !check.passed)
    }
}

pub fn audit_build(
    build: &PilotBuild,
    cases: &[CaseSpec],
    corpus: &CorpusFile,
) -> Result<AuditReport, GoalError> {
    let mut checks = Vec::new();
    let reference: ReplayReference = serde_json::from_slice(&build.reference)
        .map_err(|error| GoalError::Invalid(format!("reference: {error}")))?;
    check(
        &mut checks,
        "reference_schema",
        reference.schema == crate::replay::REPLAY_REFERENCE_SCHEMA,
        format!("schema is {}", reference.schema),
    );
    check(
        &mut checks,
        "reference_case_count",
        reference.cases.len() == build.tasksheet.cases.len(),
        format!(
            "{} reference cases, {} task cases",
            reference.cases.len(),
            build.tasksheet.cases.len()
        ),
    );
    let same_inputs =
        reference
            .cases
            .iter()
            .zip(&build.tasksheet.cases)
            .all(|(reference_case, task)| {
                reference_case.case_id == task.case_id && reference_case.input == task.input
            });
    check(
        &mut checks,
        "reference_matches_tasksheet",
        same_inputs,
        "reference input bytes equal task-sheet input bytes".into(),
    );
    check(
        &mut checks,
        "reference_has_answers",
        reference
            .cases
            .iter()
            .all(|case| !case.expected_answer.is_empty()),
        "every reference case has a non-empty expected answer".into(),
    );

    let mut ids = BTreeSet::new();
    for case in &reference.cases {
        if !ids.insert(case.case_id.clone()) {
            check(
                &mut checks,
                "reference_case_ids_unique",
                false,
                format!("duplicate case_id {}", case.case_id),
            );
        }
    }
    let mut inputs = BTreeSet::new();
    let mut duplicate_input = None;
    for case in &reference.cases {
        if !inputs.insert(crate::canonical::sha256_hex(case.input.as_bytes())) {
            duplicate_input = Some(case.case_id.clone());
        }
    }
    check(
        &mut checks,
        "reference_inputs_unique",
        duplicate_input.is_none(),
        duplicate_input.unwrap_or_else(|| "all reference input bytes are unique".into()),
    );

    let mut core_by_split = [BTreeSet::<String>::new(), BTreeSet::<String>::new()];
    let split_index = |split: crate::retrieval_pilot::Split| match split {
        crate::retrieval_pilot::Split::Train => 0,
        crate::retrieval_pilot::Split::Holdout => 1,
    };
    let mut all_cores = BTreeSet::new();
    let mut duplicate_core = None;
    for case in cases {
        let digest = core_digest(case)?;
        if !all_cores.insert(digest.clone()) {
            duplicate_core = Some(case.case_id.clone());
        }
        core_by_split[split_index(case.split)].insert(digest);
    }
    let overlap: Vec<&String> = core_by_split[0].intersection(&core_by_split[1]).collect();
    check(
        &mut checks,
        "case_core_digests_unique",
        duplicate_core.is_none(),
        duplicate_core.unwrap_or_else(|| "all case cores are byte-distinct".into()),
    );
    check(
        &mut checks,
        "train_holdout_cores_disjoint",
        overlap.is_empty(),
        if overlap.is_empty() {
            "no training core digest appears in the holdout".into()
        } else {
            format!("{} training cores reappear in the holdout", overlap.len())
        },
    );

    let split = build.manifest.split;
    let mut expected_cases: Vec<&CaseSpec> =
        cases.iter().filter(|case| case.split == split).collect();
    expected_cases.sort_by(|a, b| a.case_id.cmp(&b.case_id));
    let mut observed: Vec<&str> = build
        .manifest
        .cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    observed.sort_unstable();
    let expected_ids: Vec<&str> = expected_cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    check(
        &mut checks,
        "split_cases_match",
        observed == expected_ids,
        format!(
            "{} manifest cases for split {}",
            observed.len(),
            split.as_str()
        ),
    );

    let expected_cases_digest = digest_of(
        &build
            .manifest
            .cases
            .iter()
            .map(|case| case.core_digest.clone())
            .collect::<Vec<_>>(),
    )
    .map_err(GoalError::from)?;
    check(
        &mut checks,
        "cases_digest_matches",
        expected_cases_digest == build.manifest.cases_digest,
        "manifest cases digest matches its ordered core digests".into(),
    );
    let expected_corpus_digest = crate::retrieval_pilot::corpus_digest(&corpus.docs)?;
    check(
        &mut checks,
        "corpus_digest_matches",
        expected_corpus_digest == build.manifest.corpus_digest,
        "manifest corpus digest matches the supplied corpus".into(),
    );

    let mut budget_ok = true;
    let mut budget_detail = format!(
        "{} cases use k={} and inputs of at most 1 MiB",
        build.manifest.cases.len(),
        build.manifest.retrieval.k
    );
    for record in &build.manifest.cases {
        let Some(task) = build
            .tasksheet
            .cases
            .iter()
            .find(|case| case.case_id == record.case_id)
        else {
            budget_ok = false;
            budget_detail = format!("case {} missing from task sheet", record.case_id);
            break;
        };
        if task.input.len() != record.input_bytes {
            budget_ok = false;
            budget_detail = format!(
                "case {} input {} bytes but manifest says {}",
                record.case_id,
                task.input.len(),
                record.input_bytes
            );
            break;
        }
        if task.input.len() > 1024 * 1024 {
            budget_ok = false;
            budget_detail = format!("case {} input exceeds 1 MiB", record.case_id);
            break;
        }
        if record.retrieved_doc_ids.len() != build.manifest.retrieval.k {
            budget_ok = false;
            budget_detail = format!(
                "case {} retrieved {} docs, expected {}",
                record.case_id,
                record.retrieved_doc_ids.len(),
                build.manifest.retrieval.k
            );
            break;
        }
        for doc_id in &record.retrieved_doc_ids {
            let Some(doc) = corpus.docs.iter().find(|doc| &doc.doc_id == doc_id) else {
                budget_ok = false;
                budget_detail = format!("case {} selected unknown doc {doc_id}", record.case_id);
                break;
            };
            if doc.domain != record.domain {
                budget_ok = false;
                budget_detail = format!(
                    "case {} selected doc {doc_id} from another domain",
                    record.case_id
                );
                break;
            }
        }
    }
    check(&mut checks, "packet_budget", budget_ok, budget_detail);
    let mut truncated = None;
    for record in &build.manifest.cases {
        for doc_id in &record.retrieved_doc_ids {
            if let Some(doc) = corpus.docs.iter().find(|doc| &doc.doc_id == doc_id) {
                let overhead = doc.doc_id.len() + doc.title.len() + 32;
                if doc.text.len() + overhead > build.manifest.retrieval.slot_bytes {
                    truncated = Some(format!(
                        "doc {doc_id} does not fit a {} byte slot without truncation",
                        build.manifest.retrieval.slot_bytes
                    ));
                }
            }
        }
    }
    check(
        &mut checks,
        "no_doc_truncation",
        truncated.is_none(),
        truncated.unwrap_or_else(|| "every selected note fits its slot whole".into()),
    );
    check(
        &mut checks,
        "instructions_stable",
        build.manifest.budgets.instructions_digest
            == crate::canonical::sha256_hex(
                crate::retrieval_pilot::RESPONDER_INSTRUCTIONS.as_bytes(),
            ),
        "instructions digest matches the frozen instruction text".into(),
    );

    let tasksheet_json = serde_json::to_string(&build.tasksheet).map_err(GoalError::from)?;
    let forbidden = [
        "expected_answer",
        "gold_phrase",
        "\"family\"",
        "\"split\"",
        "\"oracle\"",
    ];
    let leaked: Vec<&str> = forbidden
        .iter()
        .copied()
        .filter(|needle| tasksheet_json.contains(needle))
        .collect();
    check(
        &mut checks,
        "public_surface_keys",
        leaked.is_empty(),
        if leaked.is_empty() {
            "task sheet has no answer, family, split or oracle keys".into()
        } else {
            format!("task sheet contains {leaked:?}")
        },
    );

    let mut phrase_leak = None;
    for case in cases {
        let task = build
            .tasksheet
            .cases
            .iter()
            .find(|task| task.case_id == case.case_id);
        if let Some(task) = task
            && task.input.contains(&case.gold_phrase)
        {
            phrase_leak = Some(format!(
                "case {} input contains its gold phrase",
                case.case_id
            ));
        }
        for doc in &corpus.docs {
            if doc.title.contains(&case.gold_phrase) || doc.text.contains(&case.gold_phrase) {
                phrase_leak = Some(format!(
                    "corpus doc {} contains the gold phrase for {}",
                    doc.doc_id, case.case_id
                ));
            }
        }
    }
    check(
        &mut checks,
        "no_gold_phrase_leak",
        phrase_leak.is_none(),
        phrase_leak.unwrap_or_else(|| {
            "no supplied gold phrase appears in the public surface or corpus".into()
        }),
    );

    Ok(AuditReport {
        checks,
        limitations: limitations(),
    })
}

pub fn audit_pair(
    baseline: &PacketManifest,
    utility: &PacketManifest,
) -> Result<AuditReport, GoalError> {
    let mut checks = Vec::new();
    check(
        &mut checks,
        "same_task",
        baseline.task == utility.task,
        "both arms declare the same task".into(),
    );
    check(
        &mut checks,
        "arm_order",
        baseline.arm == crate::retrieval_pilot::Arm::Baseline
            && utility.arm == crate::retrieval_pilot::Arm::Utility,
        "the first manifest is baseline and the second is utility".into(),
    );
    check(
        &mut checks,
        "same_split",
        baseline.split == utility.split && baseline.split == crate::retrieval_pilot::Split::Holdout,
        "both arms use the holdout split".into(),
    );
    check(
        &mut checks,
        "same_cases",
        baseline.cases_digest == utility.cases_digest,
        "both arms share the ordered case core digests".into(),
    );
    check(
        &mut checks,
        "same_retrieval_budget",
        baseline.retrieval.k == utility.retrieval.k
            && baseline.retrieval.slot_bytes == utility.retrieval.slot_bytes,
        format!(
            "k {} vs {}, slot_bytes {} vs {}",
            baseline.retrieval.k,
            utility.retrieval.k,
            baseline.retrieval.slot_bytes,
            utility.retrieval.slot_bytes
        ),
    );
    check(
        &mut checks,
        "same_corpus",
        baseline.corpus_digest == utility.corpus_digest,
        "both arms bind the same corpus digest".into(),
    );
    check(
        &mut checks,
        "same_instructions",
        baseline.budgets.instructions_digest == utility.budgets.instructions_digest,
        "both arms use the same frozen instruction text".into(),
    );
    let baseline_ids: Vec<&str> = baseline
        .cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    let utility_ids: Vec<&str> = utility
        .cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    check(
        &mut checks,
        "same_case_ids",
        baseline_ids == utility_ids,
        "both arms list the same ordered case IDs".into(),
    );
    check(
        &mut checks,
        "same_case_metadata",
        baseline
            .cases
            .iter()
            .zip(&utility.cases)
            .all(|(left, right)| left.domain == right.domain && left.family == right.family),
        "both arms keep the same domain and family labels".into(),
    );
    let budgets_equal = baseline
        .budgets
        .packet_bytes_by_case
        .iter()
        .zip(&utility.budgets.packet_bytes_by_case)
        .all(|(left, right)| {
            left.case_id == right.case_id && left.input_bytes == right.input_bytes
        });
    check(
        &mut checks,
        "matched_packet_bytes",
        budgets_equal,
        "each case has equal byte length in both arms".into(),
    );
    let differing = baseline
        .cases
        .iter()
        .zip(&utility.cases)
        .filter(|(left, right)| left.retrieved_doc_ids != right.retrieved_doc_ids)
        .count();
    check(
        &mut checks,
        "selection_comparison",
        true,
        if differing > 0 {
            format!("{differing} cases retrieve a different document set")
        } else {
            "both arms selected identical documents; this is a null manipulation, not an error"
                .into()
        },
    );
    check(
        &mut checks,
        "utility_source_present",
        utility.retrieval.utility_digest.is_some(),
        "the utility arm records its utility-file digest".into(),
    );
    Ok(AuditReport {
        checks,
        limitations: limitations(),
    })
}

fn limitations() -> Vec<String> {
    vec![
        "Core digests prove byte-level new inputs, not semantic novelty; shared rule families are disclosed."
        .into(),
        "Gold-phrase scanning is substring-based over the supplied corpus and inputs; it is not a full answer-leak proof."
            .into(),
        "No process isolation, chronology, model seed, token count, dollar cost or wall-clock measurement is claimed."
            .into(),
        "The verifier does not prove the reference predates candidate answers or that the responder saw only the task sheet."
            .into(),
    ]
}

fn check(checks: &mut Vec<AuditCheck>, name: &str, passed: bool, detail: String) {
    checks.push(AuditCheck {
        name: name.to_string(),
        passed,
        detail,
    });
}
