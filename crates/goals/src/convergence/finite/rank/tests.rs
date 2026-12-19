mod authority;
mod fixture;
mod probe;
mod ranking;

use super::engine::{Authority, Doc, DocId, Outcome};
use std::collections::{BTreeMap, BTreeSet};

fn independent_hits(
    docs: &[Doc],
    visible: u64,
    authority: &Authority,
    terms: &[String],
) -> Vec<(DocId, u8, u64, u64, u64)> {
    let wanted: BTreeSet<String> = terms
        .iter()
        .map(|term| term.to_ascii_lowercase())
        .filter(|term| !term.is_empty())
        .collect();
    let selected = docs
        .iter()
        .filter(|d| d.id.position <= visible && authority.allows(d.id));
    let n = selected.clone().count() as u64;
    let total = selected.clone().map(|d| d.tokens).sum::<u64>();
    let mut rows = Vec::new();
    for doc in selected {
        if wanted.is_empty() {
            continue;
        }
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for raw in doc.text.split_ascii_whitespace() {
            let term = raw.to_ascii_lowercase();
            if wanted.contains(&term) {
                *counts.entry(term).or_insert(0) += 1;
            }
        }
        if counts.len() != wanted.len() {
            continue;
        }
        let freq: u64 = counts.values().sum();
        let weighted = 4 * u128::from(freq) * u128::from(total);
        let den = weighted + u128::from(total) + 3 * u128::from(doc.tokens) * u128::from(n);
        if den == 0 {
            continue;
        }
        let ppm = u64::try_from(weighted * 1_000_000 / den).unwrap_or(u64::MAX);
        rows.push((doc.id, doc.id.key, freq, doc.tokens, ppm, weighted, den));
    }
    let mut sorted = rows;
    sorted.sort_by(|left, right| {
        let left_score = left.5 * right.6;
        let right_score = right.5 * left.6;
        right_score
            .cmp(&left_score)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.0.cmp(&right.0))
    });
    sorted
        .into_iter()
        .map(|(id, key, freq, len, ppm, _, _)| (id, key, freq, len, ppm))
        .collect()
}

fn hit_rows(outcome: &Outcome) -> Vec<(DocId, u8, u64, u64, u64)> {
    outcome
        .hits()
        .unwrap_or(&[])
        .iter()
        .map(|hit| (hit.id, hit.key, hit.freq, hit.len, hit.ppm))
        .collect()
}
