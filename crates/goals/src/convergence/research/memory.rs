//! Scope-filtered historical decision memory ranked by mechanistic overlap.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::GoalError;
use crate::canonical::digest_of;
use crate::discovery::{DesignEntry, Disposition};

use super::lexicon::Lexicon;

const MAX_RANKED_DECISIONS: usize = 16;
const MAX_HISTORY_TEXT_CHARS: usize = 192;

#[derive(Serialize)]
pub(crate) struct MatchedTerm {
    pub mechanism: String,
    pub term: String,
}

#[derive(Serialize)]
pub(crate) struct RankedDecision {
    pub family: String,
    pub sequence: u64,
    pub run_id: String,
    pub disposition: &'static str,
    pub finding: String,
    pub finding_truncated: bool,
    pub reopen_if: String,
    pub reopen_if_truncated: bool,
    pub earlier_count: usize,
    pub decision_digest: String,
    pub matched_mechanisms: Vec<String>,
    pub matched_terms: Vec<MatchedTerm>,
    pub matched_mechanism_count: usize,
    pub matched_term_count: usize,
}

#[derive(Serialize)]
pub(crate) struct HistoryReport {
    pub task: String,
    pub state: &'static str,
    pub no_prior: bool,
    pub no_mechanism: bool,
    pub scoped_entries: usize,
    pub scoped_families: usize,
    pub ranked_count: usize,
    pub ranked_omitted: usize,
    pub earlier_count: usize,
    pub decision_digest: String,
    pub ranked: Vec<RankedDecision>,
}

pub(crate) fn build(
    task: &str,
    history: &[DesignEntry],
    source_terms: &BTreeSet<(usize, usize)>,
    source_mechanisms: &BTreeSet<usize>,
    lexicon: &Lexicon,
) -> Result<HistoryReport, GoalError> {
    let mut scoped: Vec<&DesignEntry> = history
        .iter()
        .filter(|entry| entry.note.task.task.as_str() == task)
        .collect();
    scoped.sort_by(|a, b| {
        a.note
            .task
            .failure_family
            .cmp(&b.note.task.failure_family)
            .then_with(|| a.sequence.cmp(&b.sequence))
            .then_with(|| a.run_id.cmp(&b.run_id))
            .then_with(|| a.note.evidence_sha256.cmp(&b.note.evidence_sha256))
    });
    let decision_digest = digest_of(&scoped)?;
    let no_prior = scoped.is_empty();

    let mut groups: BTreeMap<&str, Vec<&DesignEntry>> = BTreeMap::new();
    for entry in &scoped {
        groups
            .entry(entry.note.task.failure_family.as_str())
            .or_default()
            .push(*entry);
    }

    let mut earlier_total = 0usize;
    let mut ranked = Vec::new();
    for (family, mut group) in groups {
        group.sort_by(|a, b| {
            a.sequence
                .cmp(&b.sequence)
                .then_with(|| a.run_id.cmp(&b.run_id))
        });
        earlier_total += group.len().saturating_sub(1);
        let Some(latest) = group.last().copied() else {
            continue;
        };
        let note = &latest.note;
        let mut fields: Vec<&str> = vec![
            note.task.failure_family.as_str(),
            note.hypothesis.as_str(),
            note.change.strongest_control.as_str(),
            note.change.binding_constraint.as_str(),
            note.change.mechanism.as_str(),
            note.change.displaced_work.as_str(),
            note.change.distinguishing_case.as_str(),
            note.change.stop_if.as_str(),
            note.finding.as_str(),
            note.reopen_if.as_str(),
        ];
        fields.extend(note.prior_art.iter().map(String::as_str));
        if let Some(revisit) = &note.revisit {
            fields.push(revisit.changed_assumption.as_str());
        }
        let extraction = lexicon.extract(&fields, false);
        let matched_mechanisms: Vec<String> = extraction
            .mechanism_indices
            .iter()
            .filter(|index| source_mechanisms.contains(index))
            .map(|index| lexicon.mechanism_id(*index).to_string())
            .collect();
        let mut matched_terms = Vec::new();
        for &(mechanism, term) in source_terms.intersection(&extraction.term_keys) {
            if let Some(spec) = lexicon.term(mechanism, term) {
                matched_terms.push(MatchedTerm {
                    mechanism: lexicon.mechanism_id(mechanism).to_string(),
                    term: spec.text.to_string(),
                });
            }
        }
        let (finding, finding_truncated) = clip(note.finding.as_str(), MAX_HISTORY_TEXT_CHARS);
        let (reopen_if, reopen_if_truncated) =
            clip(note.reopen_if.as_str(), MAX_HISTORY_TEXT_CHARS);
        ranked.push(RankedDecision {
            family: family.to_string(),
            sequence: latest.sequence,
            run_id: latest.run_id.clone(),
            disposition: disposition_label(&note.disposition),
            finding,
            finding_truncated,
            reopen_if,
            reopen_if_truncated,
            earlier_count: group.len().saturating_sub(1),
            decision_digest: digest_of(latest)?,
            matched_mechanism_count: matched_mechanisms.len(),
            matched_term_count: matched_terms.len(),
            matched_mechanisms,
            matched_terms,
        });
    }
    ranked.sort_by(|a, b| {
        b.matched_term_count
            .cmp(&a.matched_term_count)
            .then_with(|| b.matched_mechanism_count.cmp(&a.matched_mechanism_count))
            .then_with(|| b.sequence.cmp(&a.sequence))
            .then_with(|| a.family.cmp(&b.family))
            .then_with(|| a.run_id.cmp(&b.run_id))
    });
    let total_families = ranked.len();
    ranked.truncate(MAX_RANKED_DECISIONS);
    let ranked_omitted = total_families - ranked.len();
    let no_mechanism = !no_prior
        && ranked
            .iter()
            .all(|entry| entry.matched_mechanism_count == 0);
    let state = if no_prior {
        "no_prior"
    } else if no_mechanism {
        "no_mechanism"
    } else {
        "prior"
    };
    Ok(HistoryReport {
        task: task.to_string(),
        state,
        no_prior,
        no_mechanism,
        scoped_entries: scoped.len(),
        scoped_families: total_families,
        ranked_count: ranked.len(),
        ranked_omitted,
        earlier_count: earlier_total,
        decision_digest,
        ranked,
    })
}

fn clip(text: &str, max_chars: usize) -> (String, bool) {
    let mut out = String::new();
    let mut truncated = false;
    for (index, ch) in text.chars().enumerate() {
        if index >= max_chars {
            truncated = true;
            break;
        }
        out.push(ch);
    }
    if truncated {
        out.push_str("...");
    }
    (out, truncated)
}

fn disposition_label(disposition: &Disposition) -> &'static str {
    match disposition {
        Disposition::Equivalent => "equivalent",
        Disposition::Pivot => "pivot",
        Disposition::Blocked => "blocked",
        Disposition::Refine => "refine",
    }
}
