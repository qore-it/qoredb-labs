//! Reviewed primary-source research intake indexed by mechanism.
//! Notes are deterministic, non-promoting provenance; evidence never transfers.

mod lexicon;
mod memory;
mod validate;

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

use crate::GoalError;
use crate::canonical::{digest_of, sha256_hex};
use crate::discovery::DesignEntry;

use lexicon::{Extraction, FIELDS, Lexicon, VOCAB};
use memory::HistoryReport;
use validate::{MAX_OUTPUT_BYTES, Source};

pub(crate) const REPORT_SCHEMA: &str = "qoredb-goals/research-index/v1";

#[derive(Serialize)]
struct SourceMatchOut {
    mechanism: &'static str,
    term: &'static str,
    kind: &'static str,
    field: &'static str,
    snippet: String,
}

#[derive(Serialize)]
struct SourceOut {
    id: String,
    title: String,
    url: String,
    section: String,
    reviewed: String,
    finding: String,
    limit: String,
    test: String,
    mechanisms: Vec<&'static str>,
    mechanism_status: &'static str,
    match_count: usize,
    matches_truncated: bool,
    matches: Vec<SourceMatchOut>,
    source_digest: String,
}

#[derive(Serialize)]
struct ByMechMatchOut {
    source_id: String,
    term: &'static str,
    kind: &'static str,
    field: &'static str,
    snippet: String,
}

#[derive(Serialize)]
struct ByMechanismOut {
    mechanism: &'static str,
    covered: bool,
    source_ids: Vec<String>,
    matches: Vec<ByMechMatchOut>,
}

#[derive(Serialize)]
struct CoverageOut {
    mechanism: &'static str,
    covered: bool,
    source_ids: Vec<String>,
}

#[derive(Serialize)]
struct ChallengeCore<'a> {
    source_id: &'a str,
    test: &'a str,
    conditions: &'a [String],
    likely_axes: &'a [&'static str],
    evidence_transferable: bool,
    non_promoting: bool,
    status: &'a str,
    source_digest: &'a str,
}

#[derive(Serialize)]
struct ChallengeOut {
    source_id: String,
    test: String,
    conditions: Vec<String>,
    likely_axes: Vec<&'static str>,
    evidence_transferable: bool,
    non_promoting: bool,
    status: &'static str,
    source_digest: String,
    challenge_digest: String,
}

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    task: String,
    non_promoting: bool,
    promotion_authorized: bool,
    raw_sha256: String,
    sources_digest: String,
    history_digest: String,
    vocabulary: Vec<&'static str>,
    coverage: Vec<CoverageOut>,
    missing_coverage: Vec<&'static str>,
    unmechanized_source_ids: Vec<String>,
    by_mechanism: Vec<ByMechanismOut>,
    sources: Vec<SourceOut>,
    challenges: Vec<ChallengeOut>,
    history: HistoryReport,
}

/// Index a strict intake document against optional, task-scoped design memory.
pub fn index(raw: &[u8], history: &[DesignEntry]) -> Result<Value, GoalError> {
    let intake = validate::parse(raw)?;
    let lexicon = Lexicon::build();
    let mut ordered: Vec<&Source> = intake.sources.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    let sources_digest = digest_of(&ordered)?;

    let mut source_terms = BTreeSet::new();
    let mut source_mechanisms = BTreeSet::new();
    let mut indexed: Vec<(&Source, Extraction, String)> = Vec::new();
    for source in &ordered {
        let fields = [
            source.title.as_str(),
            source.section.as_str(),
            source.finding.as_str(),
            source.limit.as_str(),
            source.test.as_str(),
        ];
        let extraction = lexicon.extract(&fields, true);
        source_terms.extend(extraction.term_keys.iter().copied());
        source_mechanisms.extend(extraction.mechanism_indices.iter().copied());
        indexed.push((*source, extraction, digest_of(*source)?));
    }

    let history = memory::build(
        &intake.task,
        history,
        &source_terms,
        &source_mechanisms,
        &lexicon,
    )?;
    let history_digest = history.decision_digest.clone();

    let mut coverage = Vec::new();
    let mut missing_coverage = Vec::new();
    let mut by_mechanism = Vec::new();
    for (mechanism_index, mechanism_id) in VOCAB.iter().copied().enumerate() {
        let mut source_ids = Vec::new();
        let mut matches = Vec::new();
        for (source, extraction, _) in &indexed {
            if extraction.mechanism_indices.contains(&mechanism_index) {
                source_ids.push(source.id.clone());
            }
            for hit in &extraction.matches {
                if hit.mechanism != mechanism_index {
                    continue;
                }
                let Some(term) = lexicon.term(hit.mechanism, hit.term) else {
                    continue;
                };
                matches.push(ByMechMatchOut {
                    source_id: source.id.clone(),
                    term: term.text,
                    kind: term.kind,
                    field: FIELDS.get(hit.field).copied().unwrap_or("unknown"),
                    snippet: hit.snippet.clone(),
                });
            }
        }
        let covered = !source_ids.is_empty();
        if !covered {
            missing_coverage.push(mechanism_id);
        }
        coverage.push(CoverageOut {
            mechanism: mechanism_id,
            covered,
            source_ids: source_ids.clone(),
        });
        by_mechanism.push(ByMechanismOut {
            mechanism: mechanism_id,
            covered,
            source_ids,
            matches,
        });
    }

    let mut unmechanized_source_ids = Vec::new();
    let mut sources = Vec::new();
    let mut challenges = Vec::new();
    for (source, extraction, source_digest) in &indexed {
        let mechanisms: Vec<&'static str> = extraction
            .mechanism_indices
            .iter()
            .filter_map(|index| lexicon.mechanism(*index).map(|spec| spec.id))
            .collect();
        if mechanisms.is_empty() {
            unmechanized_source_ids.push(source.id.clone());
        }
        let matches: Vec<SourceMatchOut> = extraction
            .matches
            .iter()
            .filter_map(|hit| {
                let term = lexicon.term(hit.mechanism, hit.term)?;
                Some(SourceMatchOut {
                    mechanism: lexicon.mechanism_id(hit.mechanism),
                    term: term.text,
                    kind: term.kind,
                    field: FIELDS.get(hit.field).copied().unwrap_or("unknown"),
                    snippet: hit.snippet.clone(),
                })
            })
            .collect();
        sources.push(SourceOut {
            id: source.id.clone(),
            title: source.title.clone(),
            url: source.url.clone(),
            section: source.section.clone(),
            reviewed: source.reviewed.clone(),
            finding: source.finding.clone(),
            limit: source.limit.clone(),
            test: source.test.clone(),
            mechanism_status: if mechanisms.is_empty() {
                "no_mechanism"
            } else {
                "matched"
            },
            match_count: extraction.total_matches,
            matches_truncated: extraction.total_matches > matches.len(),
            matches,
            mechanisms,
            source_digest: source_digest.clone(),
        });

        let mut conditions = vec![format!("source limit is not transferred: {}", source.limit)];
        let mut likely_axes = Vec::new();
        for &mechanism_index in &extraction.mechanism_indices {
            let Some(spec) = lexicon.mechanism(mechanism_index) else {
                continue;
            };
            likely_axes.push(spec.id);
            conditions.push(spec.condition.to_string());
        }
        if likely_axes.is_empty() {
            conditions.push(
                "no mechanism matched; treat the note as unclassified and test locally".into(),
            );
        }
        conditions.push(
            "local evidence is required; reviewed primary-source notes are not automatically transferable"
                .into(),
        );
        let status = "unverified_local_test_required";
        let core = ChallengeCore {
            source_id: source.id.as_str(),
            test: source.test.as_str(),
            conditions: &conditions,
            likely_axes: &likely_axes,
            evidence_transferable: false,
            non_promoting: true,
            status,
            source_digest: source_digest.as_str(),
        };
        let challenge_digest = digest_of(&core)?;
        challenges.push(ChallengeOut {
            source_id: source.id.clone(),
            test: source.test.clone(),
            conditions,
            likely_axes,
            evidence_transferable: false,
            non_promoting: true,
            status,
            source_digest: source_digest.clone(),
            challenge_digest,
        });
    }

    let report = Report {
        schema: REPORT_SCHEMA,
        task: intake.task.clone(),
        non_promoting: true,
        promotion_authorized: false,
        raw_sha256: sha256_hex(raw),
        sources_digest,
        history_digest,
        vocabulary: VOCAB.to_vec(),
        coverage,
        missing_coverage,
        unmechanized_source_ids,
        by_mechanism,
        sources,
        challenges,
        history,
    };
    let value = serde_json::to_value(&report)?;
    let bytes = serde_json::to_vec(&value)?;
    if bytes.len() > MAX_OUTPUT_BYTES {
        return Err(GoalError::Invalid(
            "research intake result exceeds 512 KiB".into(),
        ));
    }
    Ok(value)
}
