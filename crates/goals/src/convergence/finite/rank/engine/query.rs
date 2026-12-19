//! Authority-aware queries over eager and bounded Side indexes.

use super::index::{CoverageState, Index, Posting, SIDE_POSITIONS};
use super::model::{
    Authority, Doc, DocId, Hit, Meter, Outcome, RefusalKind, Via, rank_frequencies, words,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TermMode {
    Literal,
    Borrow,
}

type Maps = BTreeMap<String, BTreeMap<DocId, u64>>;

fn wanted_terms(terms: &[String]) -> BTreeSet<String> {
    terms
        .iter()
        .map(|term| term.to_ascii_lowercase())
        .filter(|term| !term.is_empty())
        .collect()
}

fn empty_maps(wanted: &BTreeSet<String>) -> Maps {
    wanted
        .iter()
        .map(|term| (term.clone(), BTreeMap::new()))
        .collect()
}

fn combine_maps(wanted: &BTreeSet<String>, maps: &Maps) -> BTreeMap<DocId, u64> {
    if wanted.is_empty() {
        return BTreeMap::new();
    }
    let mut combined: Option<BTreeMap<DocId, u64>> = None;
    for term in wanted {
        let current = maps.get(term).cloned().unwrap_or_default();
        combined = Some(match combined {
            None => current,
            Some(previous) => previous
                .into_iter()
                .filter_map(|(id, freq)| current.get(&id).map(|other| (id, freq + other)))
                .collect(),
        });
    }
    combined.unwrap_or_default()
}

fn corpus_stats(docs: &[Doc], visible: u64, authority: &Authority) -> (u64, u64) {
    let mut n = 0u64;
    let mut total = 0u64;
    for doc in docs {
        if doc.id.position <= visible && authority.allows(doc.id) {
            n += 1;
            total = total.saturating_add(doc.tokens);
        }
    }
    (n, total)
}

fn combine_and_rank(
    docs: &[Doc],
    visible: u64,
    authority: &Authority,
    wanted: &BTreeSet<String>,
    maps: &Maps,
) -> Vec<Hit> {
    let (n, total) = corpus_stats(docs, visible, authority);
    let frequencies = combine_maps(wanted, maps);
    rank_frequencies(docs, &frequencies, n, total)
}

fn scan_maps(
    docs: &[Doc],
    visible: u64,
    authority: &Authority,
    wanted: &BTreeSet<String>,
    meter: &mut Meter,
) -> Maps {
    let mut maps = empty_maps(wanted);
    for doc in docs {
        if doc.id.position > visible || !authority.allows(doc.id) {
            continue;
        }
        meter.scan_docs = meter.scan_docs.saturating_add(1);
        meter.scan_bytes = meter
            .scan_bytes
            .saturating_add(u64::try_from(doc.text.len()).unwrap_or(u64::MAX));
        for word in words(&doc.text) {
            if let Some(map) = maps.get_mut(&word.norm) {
                *map.entry(doc.id).or_insert(0) += 1;
            }
        }
    }
    maps
}

fn borrow_lookup(
    index: &Index,
    docs: &[Doc],
    term: &str,
    visible: u64,
    authority: &Authority,
    meter: &mut Meter,
    refused: &mut Vec<RefusalKind>,
) -> Option<Vec<Posting>> {
    let entries = index.bucket(term);
    if entries.is_empty() {
        meter.unverified_words = meter.unverified_words.saturating_add(1);
        refused.push(RefusalKind::UnverifiedWord);
        return None;
    }
    for entry in entries {
        let locator = entry.rep;
        let Some(doc) = docs.iter().find(|doc| doc.id == locator.id) else {
            meter.refused_representatives = meter.refused_representatives.saturating_add(1);
            refused.push(RefusalKind::MissingRepresentative);
            continue;
        };
        if locator.id.position > visible
            || !authority.allows(locator.id)
            || authority.withheld.contains(&locator.id)
        {
            meter.refused_representatives = meter.refused_representatives.saturating_add(1);
            let bytes = locator.len();
            if authority.denied_keys.contains(&locator.id.key) {
                meter.denied_refusals = meter.denied_refusals.saturating_add(1);
                meter.denied_bytes_not_read = meter.denied_bytes_not_read.saturating_add(bytes);
                refused.push(RefusalKind::Denied);
            } else {
                if authority.withheld.contains(&locator.id) {
                    meter.withheld_refusals = meter.withheld_refusals.saturating_add(1);
                    meter.withheld_bytes_not_read =
                        meter.withheld_bytes_not_read.saturating_add(bytes);
                }
                refused.push(RefusalKind::Withheld);
            }
            continue;
        }
        meter.representative_checks = meter.representative_checks.saturating_add(1);
        let Some(word) = doc.text.get(locator.start..locator.end) else {
            meter.refused_representatives = meter.refused_representatives.saturating_add(1);
            refused.push(RefusalKind::MissingRepresentative);
            continue;
        };
        meter.representative_bytes = meter
            .representative_bytes
            .saturating_add(u64::try_from(word.len()).unwrap_or(u64::MAX));
        if !word.eq_ignore_ascii_case(term) {
            meter.collision_refusals = meter.collision_refusals.saturating_add(1);
            refused.push(RefusalKind::Collision);
            continue;
        }
        return Some(
            entry
                .postings
                .iter()
                .filter(|posting| posting.id.position <= visible && authority.allows(posting.id))
                .copied()
                .collect(),
        );
    }
    refused.push(RefusalKind::UnverifiedWord);
    meter.unverified_words = meter.unverified_words.saturating_add(1);
    None
}

pub(crate) fn query(
    docs: &[Doc],
    visible: u64,
    index: Option<&Index>,
    mode: TermMode,
    terms: &[String],
    authority: Option<&Authority>,
    meter: &mut Meter,
) -> Outcome {
    meter.queries = meter.queries.saturating_add(1);
    let Some(authority) = authority else {
        meter.unavailable_outcomes = meter.unavailable_outcomes.saturating_add(1);
        meter.missing_authority = meter.missing_authority.saturating_add(1);
        return Outcome::Unavailable("missing authority");
    };
    let wanted = wanted_terms(terms);
    let mut refused = Vec::new();
    let mut fallback = false;
    let mut maps = empty_maps(&wanted);
    let mut via = Via::Indexed;
    if let Some(index) = index {
        // Rebuilding coverage would touch the whole prefix. A restricted view
        // must bypass that path, even if a different representative is readable.
        if !authority.denied_keys.is_empty() || !authority.withheld.is_empty() {
            for term in &wanted {
                for e in index.bucket(term) {
                    let bytes = e.rep.len();
                    if authority.denied_keys.contains(&e.rep.id.key) {
                        meter.denied_refusals += 1;
                        meter.denied_bytes_not_read += bytes;
                    } else if authority.withheld.contains(&e.rep.id) {
                        meter.withheld_refusals += 1;
                        meter.withheld_bytes_not_read += bytes;
                    } else {
                        continue;
                    }
                    meter.refused_representatives += 1;
                }
            }
            refused.push(if authority.denied_keys.is_empty() {
                RefusalKind::Withheld
            } else {
                RefusalKind::Denied
            });
            fallback = true;
        } else if !index.dictionary_available {
            meter.unavailable_dictionary = meter.unavailable_dictionary.saturating_add(1);
            refused.push(RefusalKind::UnavailableDictionary);
            fallback = true;
        } else {
            let state = index.verify(docs, visible, meter);
            match state {
                CoverageState::Valid => {
                    let suffix_positions = visible.saturating_sub(index.through);
                    if suffix_positions > SIDE_POSITIONS {
                        meter.missing_coverage = meter.missing_coverage.saturating_add(1);
                        refused.push(RefusalKind::MissingCoverage);
                        fallback = true;
                    } else {
                        for term in &wanted {
                            if mode == TermMode::Borrow {
                                match borrow_lookup(
                                    index,
                                    docs,
                                    term,
                                    visible,
                                    authority,
                                    meter,
                                    &mut refused,
                                ) {
                                    Some(postings) => {
                                        let mut map = BTreeMap::new();
                                        for posting in postings {
                                            if posting.id.position <= visible
                                                && authority.allows(posting.id)
                                                && posting.freq > 0
                                            {
                                                *map.entry(posting.id).or_insert(0) += posting.freq;
                                            }
                                        }
                                        maps.insert(term.clone(), map);
                                        continue;
                                    }
                                    None => {
                                        fallback = true;
                                        break;
                                    }
                                }
                            }
                            let postings = match index.literal.get(term) {
                                Some(postings) => postings.as_slice(),
                                None => &[],
                            };
                            let mut map = BTreeMap::new();
                            for posting in postings {
                                if posting.id.position <= visible && authority.allows(posting.id) {
                                    *map.entry(posting.id).or_insert(0) += posting.freq;
                                }
                            }
                            maps.insert(term.clone(), map);
                        }
                        if !fallback {
                            if suffix_positions > 0 {
                                let mut suffix_docs = 0u64;
                                let mut suffix_bytes = 0u64;
                                for doc in docs {
                                    if doc.id.position <= index.through
                                        || doc.id.position > visible
                                        || !authority.allows(doc.id)
                                    {
                                        continue;
                                    }
                                    suffix_docs += 1;
                                    suffix_bytes = suffix_bytes.saturating_add(
                                        u64::try_from(doc.text.len()).unwrap_or(u64::MAX),
                                    );
                                    for word in words(&doc.text) {
                                        if let Some(map) = maps.get_mut(&word.norm) {
                                            *map.entry(doc.id).or_insert(0) += 1;
                                        }
                                    }
                                }
                                meter.suffix_docs = meter.suffix_docs.saturating_add(suffix_docs);
                                meter.suffix_bytes =
                                    meter.suffix_bytes.saturating_add(suffix_bytes);
                                meter.suffix_positions =
                                    meter.suffix_positions.saturating_add(suffix_positions);
                                via = Via::SuffixIndexed;
                            }
                            let hits = combine_and_rank(docs, visible, authority, &wanted, &maps);
                            meter.answered = meter.answered.saturating_add(1);
                            if via == Via::SuffixIndexed {
                                meter.suffix_answers = meter.suffix_answers.saturating_add(1);
                            } else {
                                meter.indexed_answers = meter.indexed_answers.saturating_add(1);
                            }
                            return Outcome::Answered { hits, via, refused };
                        }
                    }
                }
                CoverageState::Corrupted => {
                    meter.corrupted_coverage = meter.corrupted_coverage.saturating_add(1);
                    refused.push(RefusalKind::CorruptedCoverage);
                    fallback = true;
                }
                CoverageState::Stale => {
                    meter.stale_coverage = meter.stale_coverage.saturating_add(1);
                    refused.push(RefusalKind::StaleCoverage);
                    fallback = true;
                }
            }
        }
    } else {
        meter.missing_coverage = meter.missing_coverage.saturating_add(1);
        refused.push(RefusalKind::MissingCoverage);
        fallback = true;
    }
    if !fallback {
        return Outcome::Unavailable("query path did not complete");
    }
    if !authority.scan {
        if refused
            .iter()
            .any(|kind| matches!(kind, RefusalKind::Denied | RefusalKind::Withheld))
        {
            meter.denied_outcomes = meter.denied_outcomes.saturating_add(1);
            return Outcome::Denied("fallback scan not authorized");
        }
        meter.unavailable_outcomes = meter.unavailable_outcomes.saturating_add(1);
        return Outcome::Unavailable("coverage unavailable and scan not authorized");
    }
    let maps = scan_maps(docs, visible, authority, &wanted, meter);
    let hits = combine_and_rank(docs, visible, authority, &wanted, &maps);
    meter.answered = meter.answered.saturating_add(1);
    meter.fallback_answers = meter.fallback_answers.saturating_add(1);
    Outcome::Answered {
        hits,
        via: Via::FallbackScan,
        refused,
    }
}

pub(crate) fn oracle(
    docs: &[Doc],
    visible: u64,
    terms: &[String],
    authority: Option<&Authority>,
) -> Outcome {
    let Some(authority) = authority else {
        return Outcome::Unavailable("missing authority");
    };
    let wanted = terms
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let corpus = docs
        .iter()
        .filter(|d| d.id.position <= visible && authority.allows(d.id))
        .map(|d| (d, d.text.split_ascii_whitespace().collect::<Vec<_>>()))
        .collect::<Vec<_>>();
    let total = corpus
        .iter()
        .map(|(_, words)| words.len() as u128)
        .sum::<u128>();
    let mut hits = vec![];
    for (doc, words) in &corpus {
        let mut freq = 0;
        for word in &wanted {
            let count = words
                .iter()
                .filter(|v| v.eq_ignore_ascii_case(word))
                .count();
            if count == 0 {
                freq = 0;
                break;
            }
            freq += count as u64;
        }
        if freq == 0 {
            continue;
        }
        let num = total * 4 * u128::from(freq);
        let den =
            total * (4 * u128::from(freq) + 1) + 3 * (words.len() as u128) * (corpus.len() as u128);
        hits.push(Hit {
            id: doc.id,
            key: doc.id.key,
            freq,
            len: words.len() as u64,
            num,
            den,
            ppm: (num * 1_000_000 / den) as u64,
        });
    }
    hits.sort_by(|a, b| {
        (b.num * a.den)
            .cmp(&(a.num * b.den))
            .then((a.key, a.id).cmp(&(b.key, b.id)))
    });
    Outcome::Answered {
        hits,
        via: Via::FallbackScan,
        refused: Vec::new(),
    }
}

pub(crate) fn shortcut_literal(
    index: &Index,
    docs: &[Doc],
    visible: u64,
    terms: &[String],
    authority: Option<&Authority>,
) -> Vec<Hit> {
    let Some(authority) = authority else {
        return Vec::new();
    };
    let wanted = wanted_terms(terms);
    let mut maps = empty_maps(&wanted);
    for term in &wanted {
        let Some(map) = maps.get_mut(term) else {
            continue;
        };
        if let Some(postings) = index.literal.get(term) {
            for posting in postings {
                if posting.id.position <= visible && authority.allows(posting.id) {
                    *map.entry(posting.id).or_insert(0) += posting.freq;
                }
            }
        }
    }
    combine_and_rank(docs, visible, authority, &wanted, &maps)
}
