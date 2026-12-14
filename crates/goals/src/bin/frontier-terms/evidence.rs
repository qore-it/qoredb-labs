//! Observed log counts, cut widths and effective-time ties.

use crate::model::{
    EXPECTED_TRANSACTIONS, EXPECTED_VERSIONS, History, Result, VersionId, fail, words,
};
use std::collections::{BTreeMap, BTreeSet};

pub struct LogStats {
    pub transactions: usize,
    pub versions: usize,
    pub text_bytes: u64,
    pub tokens: u64,
    pub term_doc_pairs: u64,
    pub distinct_terms: u64,
    pub literal_bytes: u64,
    pub duplicate_documents: u64,
    pub actors: BTreeMap<u32, u64>,
    pub version_policies: BTreeSet<u64>,
}

pub fn log_stats(history: &History) -> Result<LogStats> {
    let transactions = history.long_log();
    let versions = history.long_log_versions();
    if transactions.len() != EXPECTED_TRANSACTIONS || versions.len() != EXPECTED_VERSIONS {
        return fail(format!(
            "long log has {} transactions and {} versions",
            transactions.len(),
            versions.len()
        ));
    }
    let mut terms: BTreeSet<String> = BTreeSet::new();
    let mut text_bytes = 0u64;
    let mut tokens = 0u64;
    let mut pairs = 0u64;
    let mut literal_bytes = 0u64;
    let mut duplicates = 0u64;
    let mut actors: BTreeMap<u32, u64> = BTreeMap::new();
    let mut version_policies: BTreeSet<u64> = BTreeSet::new();
    for version in &versions {
        *actors.entry(version.actor).or_default() += 1;
        version_policies.insert(version.policy);
        let Some(text) = version.text() else {
            continue;
        };
        text_bytes += u64::try_from(text.len()).expect("bounded");
        let words = words(text);
        tokens += u64::try_from(words.len()).expect("bounded");
        let unique: BTreeSet<&str> = words.iter().map(|word| word.norm.as_str()).collect();
        pairs += u64::try_from(unique.len()).expect("bounded");
        if unique.len() < words.len() {
            duplicates += 1;
        }
        for term in unique {
            if terms.insert(term.to_string()) {
                literal_bytes += u64::try_from(term.len()).expect("bounded");
            }
        }
    }
    Ok(LogStats {
        transactions: transactions.len(),
        versions: versions.len(),
        text_bytes,
        tokens,
        term_doc_pairs: pairs,
        distinct_terms: u64::try_from(terms.len()).expect("bounded"),
        literal_bytes,
        duplicate_documents: duplicates,
        actors,
        version_policies,
    })
}

#[derive(Clone, Debug)]
pub struct TieExample {
    pub key: u32,
    pub time: i64,
    pub versions: Vec<VersionId>,
}

#[derive(Clone, Debug)]
pub struct CutEvidence {
    pub recorded_cuts: usize,
    pub tie_groups: usize,
    pub max_width: usize,
    pub example: Option<(u64, Vec<u64>)>,
    pub time_tie_groups: usize,
    pub time_tie_versions: usize,
    pub max_time_width: usize,
    pub time_example: Option<TieExample>,
}

pub fn cut_evidence(history: &History) -> CutEvidence {
    let mut widths: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for transaction in history.long_log() {
        widths
            .entry(transaction.cut.through)
            .or_default()
            .push(transaction.position);
    }
    let tie_groups = widths.values().filter(|group| group.len() > 1).count();
    let max_width = widths.values().map(Vec::len).max().unwrap_or(0);
    let example = widths
        .iter()
        .find(|(_, group)| group.len() > 1)
        .map(|(through, group)| {
            let mut positions = group.clone();
            positions.sort_unstable();
            (*through, positions)
        });
    let mut times: BTreeMap<(u16, u32, i64), Vec<VersionId>> = BTreeMap::new();
    for version in history.long_log_versions() {
        times
            .entry((version.id.branch, version.key, version.time))
            .or_default()
            .push(version.id);
    }
    let time_tie_groups = times.values().filter(|group| group.len() > 1).count();
    let time_tie_versions: usize = times
        .values()
        .filter(|group| group.len() > 1)
        .map(Vec::len)
        .sum();
    let max_time_width = times.values().map(Vec::len).max().unwrap_or(0);
    let time_example = times
        .iter()
        .filter(|(_, group)| group.len() > 1)
        .max_by_key(|(_, group)| group.len())
        .map(|((_, key, time), group)| {
            let mut versions = group.clone();
            versions.sort_unstable();
            TieExample {
                key: *key,
                time: *time,
                versions,
            }
        });
    CutEvidence {
        recorded_cuts: widths.len(),
        tie_groups,
        max_width,
        example,
        time_tie_groups,
        time_tie_versions,
        max_time_width,
        time_example,
    }
}
