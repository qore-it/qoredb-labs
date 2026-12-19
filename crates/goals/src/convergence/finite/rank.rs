//! D063 finite-service rank probe over the ten reconstructed D048 windows.

mod engine;
#[cfg(test)]
mod tests;

use super::evidence::{Document, Inputs, SCHEMA};
use crate::GoalError;
use crate::canonical::digest_of;
use engine::{
    Authority, Doc, DocId, Index, Meter, SIDE_POSITIONS, TermMode, hits_digest, oracle, query,
    run_controls, tie_groups, token_count, vocab,
};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const EXPECTED: [(&str, usize, usize); 10] = [
    ("Open", 0, 32),
    ("Open", 1, 32),
    ("Open", 2, 32),
    ("Guarded", 0, 32),
    ("Guarded", 1, 20),
    ("Guarded", 2, 20),
    ("Reply", 0, 32),
    ("Reply", 1, 32),
    ("Reply", 2, 32),
    ("Abandon", 0, 32),
];

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct Counts {
    pub postings: u64,
    pub vocabulary: u64,
    pub literals: u64,
}

struct ShapeData {
    name: &'static str,
    docs: Vec<Doc>,
    max_position: u64,
    windows: Vec<usize>,
}

fn invalid(message: &str) -> GoalError {
    GoalError::Invalid(message.to_owned())
}

fn validate_text(text: &str) -> Result<(), GoalError> {
    if text.len() != 472 {
        return Err(invalid("document text is not 472 bytes"));
    }
    if !text.is_ascii() {
        return Err(invalid("document text is not ASCII"));
    }
    if text
        .bytes()
        .any(|byte| !byte.is_ascii_whitespace() && !byte.is_ascii_alphanumeric())
    {
        return Err(invalid("document text contains a non-alphanumeric byte"));
    }
    if text.split_ascii_whitespace().next().is_none() {
        return Err(invalid("document text has no terms"));
    }
    Ok(())
}

fn build_shapes(inputs: &Inputs, docs: &[Vec<Document>]) -> Result<Vec<ShapeData>, GoalError> {
    if inputs.schema != SCHEMA {
        return Err(invalid("unexpected finite rank input schema"));
    }
    if inputs.windows.len() != EXPECTED.len() || docs.len() != EXPECTED.len() {
        return Err(invalid("expected ten ordered finite rank windows"));
    }
    let mut grouped: BTreeMap<&'static str, (Vec<Doc>, Vec<usize>)> = BTreeMap::new();
    for (index, (name, ordinal, expected_docs)) in EXPECTED.iter().enumerate() {
        let window = &inputs.windows[index];
        if window.shape.as_str() != *name {
            return Err(invalid("window shape order changed"));
        }
        if docs[index].len() != *expected_docs {
            return Err(invalid("committed Put document count changed"));
        }
        let low = u64::try_from(*ordinal).unwrap_or(u64::MAX) * 8 + 1;
        let high = u64::try_from(*ordinal).unwrap_or(u64::MAX) * 8 + 8;
        let entry = grouped.entry(*name).or_default();
        entry.1.push(index);
        for document in &docs[index] {
            validate_text(&document.text)?;
            if document.position < low || document.position > high {
                return Err(invalid(
                    "document position is not absolute 1-based within its shape window",
                ));
            }
            if document.ordinal > 3 {
                return Err(invalid("committed Put ordinal exceeds four writes"));
            }
            entry.0.push(Doc {
                id: DocId {
                    position: document.position,
                    ordinal: document.ordinal,
                    key: document.key,
                },
                text: document.text.clone(),
                tokens: token_count(&document.text),
            });
        }
    }
    let mut shapes = Vec::new();
    for name in ["Open", "Guarded", "Reply", "Abandon"] {
        let (mut shape_docs, windows) = grouped
            .remove(name)
            .ok_or_else(|| invalid("missing shape windows"))?;
        let max_position = if name == "Abandon" { 8 } else { 24 };
        let mut keys = BTreeSet::new();
        let mut identities = BTreeSet::new();
        let mut positions: BTreeMap<u64, BTreeSet<usize>> = BTreeMap::new();
        for doc in &shape_docs {
            if !keys.insert(doc.id.key) {
                return Err(invalid("overwritten entity key within shape"));
            }
            if !identities.insert(doc.id) {
                return Err(invalid("duplicate document identity"));
            }
            positions
                .entry(doc.id.position)
                .or_default()
                .insert(doc.id.ordinal);
        }
        for (position, ordinals) in &positions {
            if *position < 1 || *position > max_position {
                return Err(invalid("document position outside shape history"));
            }
            let complete = [0usize, 1, 2, 3]
                .iter()
                .all(|ordinal| ordinals.contains(ordinal));
            if ordinals.len() != 4 || !complete {
                return Err(invalid(
                    "committed position lacks four distinct Put ordinals",
                ));
            }
        }
        shape_docs.sort_by_key(|doc| doc.id);
        shapes.push(ShapeData {
            name,
            docs: shape_docs,
            max_position,
            windows,
        });
    }
    Ok(shapes)
}

fn window_counts(window: &[Document]) -> Counts {
    let mut vocabulary: BTreeSet<String> = BTreeSet::new();
    let mut postings = 0u64;
    let mut literals = 0u64;
    for document in window {
        let mut per_doc = BTreeSet::new();
        for word in document.text.split_ascii_whitespace() {
            per_doc.insert(word.to_ascii_lowercase());
        }
        postings = postings.saturating_add(u64::try_from(per_doc.len()).unwrap_or(u64::MAX));
        for term in per_doc {
            if vocabulary.insert(term.clone()) {
                literals = literals.saturating_add(u64::try_from(term.len()).unwrap_or(u64::MAX));
            }
        }
    }
    Counts {
        postings,
        vocabulary: u64::try_from(vocabulary.len()).unwrap_or(u64::MAX),
        literals,
    }
}

fn absent_term(vocabulary: &BTreeSet<String>) -> String {
    let mut index = 0usize;
    loop {
        let candidate = format!("absentterm{index}");
        if !vocabulary.contains(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn text_terms(text: &str) -> BTreeSet<String> {
    text.split_ascii_whitespace()
        .map(|word| word.to_ascii_lowercase())
        .collect()
}

fn first_pair(terms: &BTreeSet<String>) -> Option<(String, String)> {
    let mut iter = terms.iter().cloned();
    let first = iter.next()?;
    let second = iter.next()?;
    Some((first, second))
}

fn trace_add(trace: &mut String, line: &str) {
    let input = format!("{}{line}", trace.as_str());
    *trace = crate::canonical::sha256_hex(input.as_bytes());
}

fn run_shape(shape: &ShapeData, meter: &mut Meter, trace: &mut String) -> Result<(), GoalError> {
    let all_vocabulary = vocab(&shape.docs);
    let global_terms: Vec<String> = all_vocabulary.iter().cloned().collect();
    let absent = absent_term(&all_vocabulary);
    let authority = Authority::all();
    for visible in 0..=shape.max_position {
        let eager = Index::build(&shape.docs, visible);
        let previous = visible.saturating_sub(SIDE_POSITIONS);
        let bounded = Index::build(&shape.docs, previous);
        let mut visible_terms = BTreeSet::new();
        let mut current_terms = BTreeSet::new();
        let mut suffix_terms = BTreeSet::new();
        for doc in &shape.docs {
            if doc.id.position <= visible {
                visible_terms.extend(text_terms(&doc.text));
            }
            if doc.id.position == visible {
                current_terms.extend(text_terms(&doc.text));
            }
            if doc.id.position > previous && doc.id.position <= visible {
                suffix_terms.extend(text_terms(&doc.text));
            }
        }
        let mut singles = BTreeSet::new();
        singles.insert(absent.clone());
        if let Some(term) = global_terms.first() {
            singles.insert(term.clone());
        }
        if let Some(term) = global_terms.last() {
            singles.insert(term.clone());
        }
        for term in current_terms.iter().take(2) {
            singles.insert(term.clone());
        }
        for term in suffix_terms.iter().take(2) {
            singles.insert(term.clone());
        }
        let mut queries: Vec<(Vec<String>, &'static str)> = singles
            .into_iter()
            .map(|term| {
                let kind = if visible_terms.contains(&term) {
                    "single"
                } else {
                    "absent"
                };
                (vec![term], kind)
            })
            .collect();
        let pair = first_pair(&current_terms)
            .or_else(|| first_pair(&visible_terms))
            .or_else(|| first_pair(&all_vocabulary));
        if let Some((left, right)) = pair {
            let present = visible_terms.contains(&left) && visible_terms.contains(&right);
            queries.push((
                vec![left, right],
                if present {
                    "conjunction"
                } else {
                    "absent_conjunction"
                },
            ));
        }
        let first_global = global_terms
            .first()
            .cloned()
            .unwrap_or_else(|| absent.clone());
        queries.push((vec![absent.clone(), first_global], "absent_conjunction"));
        for (terms, kind) in queries {
            let configs = [
                (&eager, TermMode::Literal, "eager_literal"),
                (&eager, TermMode::Borrow, "eager_borrow"),
                (&eager, TermMode::Literal, "side_fresh_literal"),
                (&eager, TermMode::Borrow, "side_fresh_borrow"),
                (&bounded, TermMode::Literal, "side_bounded_literal"),
                (&bounded, TermMode::Borrow, "side_bounded_borrow"),
            ];
            for (index, mode, placement) in configs {
                let outcome = query(
                    &shape.docs,
                    visible,
                    Some(index),
                    mode,
                    &terms,
                    Some(&authority),
                    meter,
                );
                let expected = oracle(&shape.docs, visible, &terms, Some(&authority));
                if !outcome.same_answer(&expected) {
                    meter.mismatches = meter.mismatches.saturating_add(1);
                    return Err(invalid("indexed query differs from exact scan"));
                }
                meter.oracle_matches = meter.oracle_matches.saturating_add(1);
                if visible == 0 {
                    meter.genesis_queries = meter.genesis_queries.saturating_add(1);
                }
                if placement.starts_with("side_fresh") {
                    meter.fresh_queries = meter.fresh_queries.saturating_add(1);
                }
                if placement.starts_with("side_bounded") && visible > 0 {
                    meter.bounded_suffix_queries = meter.bounded_suffix_queries.saturating_add(1);
                    if visible >= SIDE_POSITIONS {
                        meter.eight_position_suffix_queries =
                            meter.eight_position_suffix_queries.saturating_add(1);
                    }
                }
                if kind == "absent" || kind == "absent_conjunction" {
                    meter.absent_queries = meter.absent_queries.saturating_add(1);
                }
                if terms.len() > 1 {
                    meter.conjunction_queries = meter.conjunction_queries.saturating_add(1);
                }
                let hits = outcome.hits().unwrap_or(&[]);
                let ties = tie_groups(hits);
                if ties > 0 {
                    meter.ties_seen = meter.ties_seen.saturating_add(ties);
                }
                trace_add(
                    trace,
                    &format!(
                        "{placement}:{visible}:{kind}:{}:{}",
                        terms.join("+"),
                        hits_digest(hits)
                    ),
                );
            }
        }
    }
    Ok(())
}

pub(super) fn probe(
    inputs: &Inputs,
    docs: &[Vec<Document>],
) -> Result<(Vec<Counts>, serde_json::Value), crate::GoalError> {
    let shapes = build_shapes(inputs, docs)?;
    let counts: Vec<Counts> = docs.iter().map(|window| window_counts(window)).collect();
    let mut total_meter = Meter::default();
    let mut total_trace = crate::canonical::sha256_hex(b"finite-rank");
    let mut reports = Vec::new();
    for shape in &shapes {
        let mut meter = Meter::default();
        let mut trace = crate::canonical::sha256_hex(shape.name.as_bytes());
        run_shape(shape, &mut meter, &mut trace)?;
        let control = run_controls(&shape.docs, shape.max_position, &mut meter);
        for field in [
            "missing_posting_detected",
            "corrupted_coverage_detected",
            "lost_coverage_detected",
            "stale_suffix_matched",
            "missing_authority_unavailable",
            "missing_coverage_fallback",
        ] {
            if control[field] != true {
                return Err(invalid("coverage, suffix or authority control failed"));
            }
        }
        for field in [
            "without_fallback_mismatches",
            "stale_suffix_without_scan_mismatches",
            "withheld_representatives",
            "denied_representatives",
            "unavailable_dictionary_fallbacks",
        ] {
            if control[field].as_u64().is_none_or(|n| n == 0) {
                return Err(invalid("ineffective rank challenge"));
            }
        }
        trace_add(&mut trace, &format!("controls:{}", digest_of(&control)?));
        total_meter.merge(&meter);
        trace_add(&mut total_trace, &format!("{}:{}", shape.name, trace));
        let shape_counts: Vec<Counts> = shape
            .windows
            .iter()
            .map(|index| counts[*index].clone())
            .collect();
        reports.push(json!({
            "shape": shape.name,
            "windows": shape.windows.len(),
            "documents": shape.docs.len(),
            "max_position": shape.max_position,
            "counts": shape_counts,
            "documents_sha256": digest_of(&shape.docs)?,
            "meter": meter,
            "controls": control,
            "trace_sha256": trace,
        }));
    }
    let examined = total_meter.text_bytes_examined();
    let value = json!({
        "schema": "qoredb-goals/finite-rank/v1",
        "qualification_evidence": false,
        "qualification": "none",
        "windows": counts.len(),
        "counts": counts.clone(),
        "counts_sha256": digest_of(&counts)?,
        "inputs_sha256": digest_of(inputs)?,
        "documents_sha256": digest_of(&docs)?,
        "shapes": reports,
        "totals": {
            "windows": counts.len(),
            "shapes": shapes.len(),
            "documents": shapes.iter().map(|shape| shape.docs.len()).sum::<usize>(),
            "meter": total_meter,
            "counted_text_bytes_examined": examined,
        },
        "traces_sha256": total_trace,
        "assumptions": [
            "Counts are per-window distinct term/document pairs, distinct vocabulary and distinct UTF-8 term bytes over generated 472-byte ASCII text.",
            "Diagnostic application counters only: no qualification, hardware cost, production collision rate or measured device evidence.",
            "Missing dictionary or coverage falls back only to authorized exact scan; missing authority is unavailable, never an empty answer."
        ],
    });
    Ok((counts, value))
}
