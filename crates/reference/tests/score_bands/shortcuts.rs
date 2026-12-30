use qoredb::{SearchScore, SearchSelector, Selector, Transaction};
use serde::Serialize;
use std::collections::BTreeSet;

use super::format::*;
use super::oracle::{self, RebuildStats};

#[derive(Clone, Debug, Serialize)]
pub struct ShortcutStats {
    pub suppressed_extra: usize,
    pub suppressed_extra_entities: Vec<String>,
    pub suppressed_absent: bool,
    pub stale_totals_differs: bool,
    pub stale_totals_score: SearchScore,
    pub current_score: SearchScore,
}

pub fn verify_shortcuts(transactions: &[Transaction]) -> ShortcutStats {
    let latest = SearchSelector::One(Selector::Latest);
    let correct = oracle::rerank(transactions, 65, "red", latest, &Policy::open()).unwrap();
    let stale = oracle::suppressed_shortcut(transactions, 65, "red").unwrap();
    let correct_entities: BTreeSet<_> = correct
        .items
        .iter()
        .map(|h| h.version.entity.clone())
        .collect();
    let extra: Vec<String> = stale
        .iter()
        .map(|h| h.version.entity.clone())
        .filter(|entity| !correct_entities.contains(entity))
        .collect();
    let suppressed_absent = ["edit/red", "tomb/red", "empty/red"].iter().all(|entity| {
        !correct.items.iter().any(|h| h.version.entity == *entity)
            && stale.iter().any(|h| h.version.entity == *entity)
    });
    let cut3 = oracle::rerank(transactions, 3, "one", latest, &Policy::open()).unwrap();
    let cut65 = oracle::rerank(transactions, 65, "one", latest, &Policy::open()).unwrap();
    let hit = cut65
        .items
        .iter()
        .find(|h| h.version.entity == "keep/nonterm")
        .unwrap();
    let body = hit.version.operation.payload().unwrap();
    let terms = query_terms("one").unwrap();
    let (length, counts) = term_counts(body);
    let frequency = *counts.get(&terms[0]).unwrap();
    let stale_score = score(
        length,
        frequency,
        Corpus {
            documents: cut3.documents,
            tokens: cut3.tokens,
        },
    )
    .unwrap();
    let differs = stale_score != hit.score;
    assert_eq!(extra.len(), 3);
    assert!(suppressed_absent && differs);
    ShortcutStats {
        suppressed_extra: extra.len(),
        suppressed_extra_entities: extra,
        suppressed_absent,
        stale_totals_differs: differs,
        stale_totals_score: stale_score,
        current_score: hit.score,
    }
}

pub fn verify_suffix_control(transactions: &[Transaction]) -> RebuildStats {
    oracle::suffix_rebuild_control(transactions, 3, 65)
}
