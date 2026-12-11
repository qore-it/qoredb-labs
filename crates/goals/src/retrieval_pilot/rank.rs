use std::collections::BTreeMap;

use crate::GoalError;
use crate::retrieval_pilot::types::{MemoryDoc, RankedDoc, UtilityIndex};

const K1: f64 = 1.2;
const B: f64 = 0.75;
const PRIOR_UTILITY: f64 = 0.5;

const STOPWORDS: &[&str] = &[
    "the",
    "and",
    "or",
    "of",
    "for",
    "with",
    "without",
    "that",
    "this",
    "these",
    "those",
    "what",
    "which",
    "who",
    "when",
    "where",
    "why",
    "how",
    "does",
    "do",
    "did",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "being",
    "at",
    "in",
    "on",
    "by",
    "to",
    "from",
    "after",
    "before",
    "all",
    "any",
    "each",
    "every",
    "one",
    "exactly",
    "answer",
    "answers",
    "token",
    "integer",
    "use",
    "using",
    "only",
    "case",
    "cases",
    "question",
    "scenario",
    "note",
    "notes",
    "retrieved",
    "format",
    "formatted",
    "sort",
    "sorted",
    "separate",
    "separated",
    "comma",
    "commas",
    "list",
    "lists",
    "give",
    "return",
    "returns",
];

pub fn select_baseline(
    query: &str,
    docs: &[MemoryDoc],
    k: usize,
) -> Result<Vec<RankedDoc>, GoalError> {
    if k == 0 || k > docs.len() {
        return Err(GoalError::Invalid(format!(
            "retrieval count k must be in 1..={}",
            docs.len()
        )));
    }
    let scores = bm25(query, docs);
    let mut ranked: Vec<RankedDoc> = docs
        .iter()
        .map(|doc| RankedDoc {
            doc_id: doc.doc_id.clone(),
            bm25: scores.get(&doc.doc_id).copied().unwrap_or(0.0),
            utility: 0.0,
            combined: scores.get(&doc.doc_id).copied().unwrap_or(0.0),
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.combined
            .total_cmp(&a.combined)
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });
    ranked.truncate(k);
    Ok(ranked)
}

pub fn select_utility(
    query: &str,
    docs: &[MemoryDoc],
    utility: &UtilityIndex,
    k: usize,
    weight: f64,
) -> Result<Vec<RankedDoc>, GoalError> {
    if k == 0 || k > docs.len() {
        return Err(GoalError::Invalid(format!(
            "retrieval count k must be in 1..={}",
            docs.len()
        )));
    }
    if !weight.is_finite() || weight <= 0.0 {
        return Err(GoalError::Invalid(
            "utility weight must be finite and positive".into(),
        ));
    }
    let scores = bm25(query, docs);
    let maximum = scores.values().copied().fold(0.0f64, f64::max);
    let by_doc: BTreeMap<&str, f64> = utility
        .docs
        .iter()
        .map(|doc| (doc.doc_id.as_str(), doc.utility))
        .collect();
    let mut ranked: Vec<RankedDoc> = docs
        .iter()
        .map(|doc| {
            let bm25 = scores.get(&doc.doc_id).copied().unwrap_or(0.0);
            let normalized = if maximum > 0.0 { bm25 / maximum } else { 0.0 };
            let utility_value = by_doc
                .get(doc.doc_id.as_str())
                .copied()
                .unwrap_or(PRIOR_UTILITY);
            RankedDoc {
                doc_id: doc.doc_id.clone(),
                bm25,
                utility: utility_value,
                combined: normalized + weight * utility_value,
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.combined
            .total_cmp(&a.combined)
            .then_with(|| a.doc_id.cmp(&b.doc_id))
    });
    ranked.truncate(k);
    Ok(ranked)
}

pub fn bm25(query: &str, docs: &[MemoryDoc]) -> BTreeMap<String, f64> {
    let query_terms = unique_strings(tokenize(query));
    let doc_terms: Vec<Vec<String>> = docs
        .iter()
        .map(|doc| tokenize(&format!("{} {}", doc.title, doc.text)))
        .collect();
    let count = docs.len() as f64;
    let average_length = if count > 0.0 {
        doc_terms.iter().map(Vec::len).sum::<usize>() as f64 / count
    } else {
        0.0
    };
    let mut document_frequency = BTreeMap::<&str, f64>::new();
    for terms in &doc_terms {
        for term in unique_strs(terms.iter().map(String::as_str).collect()) {
            *document_frequency.entry(term).or_insert(0.0) += 1.0;
        }
    }
    let mut scores = BTreeMap::new();
    for (doc, terms) in docs.iter().zip(&doc_terms) {
        let length = terms.len() as f64;
        let mut frequencies = BTreeMap::<&str, f64>::new();
        for term in terms {
            *frequencies.entry(term.as_str()).or_insert(0.0) += 1.0;
        }
        let mut score = 0.0;
        for term in &query_terms {
            let Some(tf) = frequencies.get(term.as_str()).copied() else {
                continue;
            };
            let df = document_frequency
                .get(term.as_str())
                .copied()
                .unwrap_or(0.0);
            let idf = ((count - df + 0.5) / (df + 0.5) + 1.0).ln();
            let denominator = tf + K1 * (1.0 - B + B * length / average_length.max(1.0));
            score += idf * tf * (K1 + 1.0) / denominator;
        }
        scores.insert(doc.doc_id.clone(), score);
    }
    scores
}

fn unique_strings(values: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    values
        .into_iter()
        .filter(|value| seen.insert(value.clone()))
        .collect()
}

fn unique_strs(values: Vec<&str>) -> Vec<&str> {
    let mut seen = std::collections::BTreeSet::new();
    values
        .into_iter()
        .filter(|value| seen.insert(*value))
        .collect()
}

pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(|token| token.to_ascii_lowercase())
        .filter(|token| !STOPWORDS.contains(&token.as_str()))
        .collect()
}
