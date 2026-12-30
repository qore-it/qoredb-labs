use qoredb::{SearchHit, SearchScore, SearchSelector, Selector, Transaction, Version};
use serde::Serialize;
use std::collections::BTreeMap;

use super::format::*;
use super::stream::compare_scores;

#[derive(Debug)]
pub struct OraclePage {
    pub items: Vec<SearchHit>,
    pub documents: u64,
    pub tokens: u64,
}

pub fn rerank(
    transactions: &[Transaction],
    cut: u64,
    text: &str,
    selector: SearchSelector,
    policy: &Policy,
) -> Result<OraclePage> {
    let terms = query_terms(text)?;
    if cut == 0 {
        return Ok(OraclePage {
            items: Vec::new(),
            documents: 0,
            tokens: 0,
        });
    }
    let mut latest: BTreeMap<String, (Version, Option<u64>, u64)> = BTreeMap::new();
    let mut all: Vec<(String, Version, Option<u64>, u64)> = Vec::new();
    for tx in transactions {
        if tx.sequence > cut {
            continue;
        }
        for event in &tx.events {
            if policy.denied.contains(&event.entity) {
                continue;
            }
            let (length, frequency) = version_measure(event.operation.payload(), &terms);
            match selector {
                SearchSelector::One(Selector::Latest) => {
                    latest.insert(event.entity.clone(), (event.clone(), length, frequency));
                }
                SearchSelector::All => {
                    all.push((event.entity.clone(), event.clone(), length, frequency));
                }
                _ => return Err(Refusal::Unsupported("oracle supports latest and all")),
            }
        }
    }
    let mut corpus = Corpus::default();
    let mut candidates: Vec<(String, Version, u64, u64)> = Vec::new();
    if let SearchSelector::One(Selector::Latest) = selector {
        for (entity, (version, length, frequency)) in latest {
            if let Some(length) = length {
                corpus.add(length)?;
                if frequency > 0 {
                    candidates.push((entity, version, length, frequency));
                }
            }
        }
    } else {
        for (entity, version, length, frequency) in all {
            if let Some(length) = length {
                corpus.add(length)?;
                if frequency > 0 {
                    candidates.push((entity, version, length, frequency));
                }
            }
        }
    }
    let mut items = Vec::with_capacity(candidates.len());
    for (entity, version, length, frequency) in candidates {
        let score = score(length, frequency, corpus)?;
        items.push((entity, version, score));
    }
    items.sort_by(|a, b| {
        compare_scores(b.2, a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| id_key(a.1.id).cmp(&id_key(b.1.id)))
    });
    let items = items
        .into_iter()
        .map(|(_, version, score)| SearchHit { version, score })
        .collect();
    Ok(OraclePage {
        items,
        documents: corpus.documents,
        tokens: corpus.tokens,
    })
}

pub fn suppressed_shortcut(
    transactions: &[Transaction],
    cut: u64,
    term: &str,
) -> Result<Vec<SearchHit>> {
    let terms = query_terms(term)?;
    let base = rerank(
        transactions,
        cut,
        term,
        SearchSelector::One(Selector::Latest),
        &Policy::open(),
    )?;
    let corpus = Corpus {
        documents: base.documents,
        tokens: base.tokens,
    };
    let mut stale: BTreeMap<String, (Version, u64, u64)> = BTreeMap::new();
    for tx in transactions {
        if tx.sequence > cut {
            continue;
        }
        for event in &tx.events {
            let (length, frequency) = version_measure(event.operation.payload(), &terms);
            if let Some(length) = length
                && frequency > 0
            {
                stale.insert(event.entity.clone(), (event.clone(), length, frequency));
            }
        }
    }
    let mut hits: Vec<(String, Version, SearchScore)> = Vec::new();
    for (entity, (version, length, frequency)) in stale {
        hits.push((entity, version, score(length, frequency, corpus)?));
    }
    hits.sort_by(|a, b| {
        compare_scores(b.2, a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| id_key(a.1.id).cmp(&id_key(b.1.id)))
    });
    Ok(hits
        .into_iter()
        .map(|(_, version, score)| SearchHit { version, score })
        .collect())
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct RebuildStats {
    pub prefix_term_entries_loaded: u64,
    pub transactions_replayed: u64,
    pub events_replayed: u64,
    pub term_entries_replayed: u64,
    pub member_removals_replayed: u64,
}

pub fn suffix_rebuild_control(
    transactions: &[Transaction],
    prefix_end: u64,
    through: u64,
) -> RebuildStats {
    let mut stats = RebuildStats::default();
    let mut base: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for tx in transactions {
        if tx.sequence > prefix_end {
            continue;
        }
        for event in &tx.events {
            if let Some(old) = base.remove(&event.entity) {
                stats.member_removals_replayed += old.len() as u64;
            }
            if let Some(body) = event.operation.payload() {
                let (_, counts) = term_counts(body);
                stats.prefix_term_entries_loaded += counts.len() as u64;
                base.insert(event.entity.clone(), counts);
            }
        }
    }
    for cut in (prefix_end + 1)..=through {
        let mut latest = base.clone();
        for tx in transactions {
            if tx.sequence <= prefix_end || tx.sequence > cut {
                continue;
            }
            stats.transactions_replayed += 1;
            for event in &tx.events {
                stats.events_replayed += 1;
                if let Some(old) = latest.remove(&event.entity) {
                    stats.member_removals_replayed += old.len() as u64;
                }
                if let Some(body) = event.operation.payload() {
                    let (_, counts) = term_counts(body);
                    stats.term_entries_replayed += counts.len() as u64;
                    latest.insert(event.entity.clone(), counts);
                }
            }
        }
    }
    stats
}
