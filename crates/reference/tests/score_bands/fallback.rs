use qoredb::{Cut, SearchHit, SearchScore, SearchSelector, Selector, Version};
use qoredb_goals::canonical::sha256_hex;
use std::collections::BTreeMap;

use super::cursor;
use super::format::*;
use super::model::Model;
use super::query::{ModelPage, QueryOptions};
use super::storage::{read_metered, tx_path};
use super::stream::{PageFields, compare_scores, page_result};

pub(super) fn query_fallback(
    model: &Model,
    cut: Cut,
    terms: &[String],
    label: &str,
    options: &QueryOptions,
    stats: &mut QueryStats,
) -> Result<ModelPage> {
    stats.fallback = true;
    let mark = options
        .after
        .as_deref()
        .map(|token| cursor::parse(token, cut, terms, options.selector, &options.policy))
        .transpose()?;
    for entity in &options.policy.denied {
        model.load_entity(entity, true, stats)?;
        stats.policy(options.examined)?;
    }
    let mut latest: BTreeMap<String, (Version, Option<u64>, u64)> = BTreeMap::new();
    let mut all: Vec<(String, Version, Option<u64>, u64)> = Vec::new();
    for sequence in 1..=cut.sequence {
        let path = tx_path(&model.root, sequence);
        let raw = read_metered(&path, stats)?.ok_or(Refusal::Gap("missing transaction file"))?;
        let expected = model
            .manifest
            .txs
            .get(&sequence)
            .ok_or(Refusal::Gap("missing published transaction"))?;
        if sha256_hex(&raw) != *expected {
            return Err(Refusal::Gap("transaction file digest mismatch"));
        }
        stats.fallback_files += 1;
        let tx: StoredTx =
            serde_json::from_slice(&raw).map_err(|_| Refusal::Gap("invalid transaction file"))?;
        if tx.sequence != sequence {
            return Err(Refusal::Gap("transaction file mismatch"));
        }
        for event in tx.events {
            stats.fallback(options.examined, 1)?;
            if options.policy.denied.contains(&event.entity) {
                continue;
            }
            let (length, frequency) = version_measure(event.operation.payload(), terms);
            match options.selector {
                SearchSelector::One(Selector::Latest) => {
                    latest.insert(event.entity.clone(), (event, length, frequency));
                }
                SearchSelector::All => {
                    all.push((event.entity.clone(), event, length, frequency));
                }
                _ => return Err(Refusal::Unsupported("score bands supports latest and all")),
            }
        }
    }
    let mut corpus = Corpus::default();
    let mut candidates: Vec<(String, Version, u64, u64)> = Vec::new();
    if let SearchSelector::One(Selector::Latest) = options.selector {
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
    let mut hits: Vec<(String, Version, SearchScore)> = Vec::with_capacity(candidates.len());
    for (entity, version, length, frequency) in candidates {
        hits.push((entity, version, score(length, frequency, corpus)?));
    }
    hits.sort_by(|a, b| {
        compare_scores(b.2, a.2)
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| id_key(a.1.id).cmp(&id_key(b.1.id)))
    });
    let start = if let Some(mark) = &mark {
        let position = hits
            .iter()
            .position(|(entity, version, score)| {
                *entity == mark.entity && version.id == mark.id && *score == mark.score
            })
            .ok_or(Refusal::InvalidCursor)?;
        position + 1
    } else {
        0
    };
    let end = hits.len().min(start.saturating_add(options.rows));
    let mut items = Vec::with_capacity(end.saturating_sub(start));
    for (_, version, score) in &hits[start..end] {
        items.push(SearchHit {
            version: version.clone(),
            score: *score,
        });
    }
    let next_mark = if end < hits.len() {
        let (entity, version, score) = &hits[end - 1];
        Some(cursor::Mark {
            entity: entity.clone(),
            id: version.id,
            score: *score,
        })
    } else {
        None
    };
    page_result(
        PageFields {
            cut,
            label,
            terms,
            corpus,
            items,
            next_mark: next_mark.as_ref(),
            options,
        },
        stats,
    )
}
