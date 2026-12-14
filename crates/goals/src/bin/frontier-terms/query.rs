//! Bounded query construction, per-view bills and executable literal/borrow paths.

use crate::corpus::{self, GrantScope, Selection, View, ViewCorpus, guarded_sequential};
use crate::index::{BorrowLookup, ENTRY_BYTES, IndexSet, POSTING_BYTES};
use crate::model::VersionId;

pub const LAST: u64 = crate::model::LAST_POSITION;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PROBES: &[&str] = &[
    "red",
    "blue",
    "green",
    "branch",
    "key",
    "apple",
    "berry",
    "plum",
    "lime",
    "orchard",
    "temporary",
    "ninth",
    "insert",
    "duplicate",
    "must",
    "abort",
    "phantom",
    "lost",
    "restored",
    "private",
    "east",
    "west",
];
pub const MAX_TERMS_PER_VIEW: usize = 28;

#[derive(Clone, Debug, Default)]
pub struct Reads {
    pub dictionary: u64,
    pub entries: u64,
    pub postings: u64,
    pub verify_raw: u64,
    pub verify_pages: u64,
    pub fallback: u64,
    pub refused: u64,
    pub refused_bytes: u64,
    pub metadata: u64,
    pub collision_candidates: u64,
    pub collision_steps: u64,
}

impl Reads {
    pub fn merge(&mut self, other: &Reads) {
        self.dictionary += other.dictionary;
        self.entries += other.entries;
        self.postings += other.postings;
        self.verify_raw += other.verify_raw;
        self.verify_pages += other.verify_pages;
        self.fallback += other.fallback;
        self.refused += other.refused;
        self.refused_bytes += other.refused_bytes;
        self.metadata += other.metadata;
        self.collision_candidates += other.collision_candidates;
        self.collision_steps += other.collision_steps;
    }

    pub fn value(&self) -> Value {
        json!({
            "literal_dictionary_bytes": self.dictionary,
            "borrow_entry_bytes": self.entries,
            "posting_bytes": self.postings,
            "verification_raw_bytes": self.verify_raw,
            "verification_pages": self.verify_pages,
            "verification_page_bytes": self.verify_pages * crate::index::REP_PAGE_BYTES,
            "fallback_guarded_bytes": self.fallback,
            "refused_representatives": self.refused,
            "refused_body_bytes": self.refused_bytes,
            "visibility_metadata_bytes": self.metadata,
            "collision_candidates": self.collision_candidates,
            "collision_steps": self.collision_steps,
        })
    }
}

pub fn views() -> Vec<View> {
    use GrantScope::{Current, Reenact};
    use Selection::{Effective, Latest};
    [
        ("root-head-latest", 0, LAST, Latest, Current),
        ("root-head-effective", 0, LAST, Effective(20), Current),
        ("root-recorded-24", 0, 24, Latest, Current),
        ("root-recorded-24-effective", 0, 24, Effective(20), Current),
        ("root-effective-32", 0, 32, Effective(20), Current),
        ("root-recorded-20", 0, 20, Latest, Current),
        ("root-recorded-21", 0, 21, Latest, Current),
        ("root-recorded-22", 0, 22, Latest, Current),
        ("root-recorded-23", 0, 23, Latest, Current),
        ("east-head", 1, LAST, Latest, Current),
        ("west-head", 2, LAST, Latest, Current),
        ("root-deny-410", 0, LAST, Latest, Reenact(410)),
        ("root-deny-cleared-413", 0, LAST, Latest, Reenact(413)),
        ("root-during-block-411", 0, LAST, Latest, Reenact(411)),
        ("east-regranted-412", 1, LAST, Latest, Reenact(412)),
    ]
    .into_iter()
    .map(|(name, branch, cut, selection, scope)| View {
        name,
        branch,
        cut,
        selection,
        scope,
    })
    .collect()
}

pub fn terms_for(corpus: &ViewCorpus) -> Vec<String> {
    let mut terms: Vec<String> = PROBES.iter().map(|term| (*term).to_string()).collect();
    let mut seen: BTreeSet<String> = terms.iter().cloned().collect();
    let longest = corpus
        .docs
        .iter()
        .flat_map(|doc| crate::model::words(&doc.text))
        .map(|word| word.norm)
        .max_by_key(String::len);
    if let Some(word) = longest
        && word.len() >= 16
        && terms.len() < MAX_TERMS_PER_VIEW
        && seen.insert(word.clone())
    {
        terms.push(word);
    }
    for doc in &corpus.docs {
        let mut words: Vec<String> = crate::model::words(&doc.text)
            .into_iter()
            .map(|word| word.norm)
            .collect();
        words.sort_by_key(|word| (std::cmp::Reverse(word.len()), word.clone()));
        for word in words {
            if terms.len() >= MAX_TERMS_PER_VIEW {
                break;
            }
            if seen.insert(word.clone()) {
                terms.push(word);
            }
        }
        if terms.len() >= MAX_TERMS_PER_VIEW {
            break;
        }
    }
    terms
}

pub(crate) fn intersect(parts: Vec<BTreeMap<VersionId, u64>>) -> BTreeMap<VersionId, u64> {
    let mut iter = parts.into_iter();
    let Some(first) = iter.next() else {
        return BTreeMap::new();
    };
    let mut result = first;
    for part in iter {
        result = result
            .into_iter()
            .filter_map(|(id, freq)| part.get(&id).map(|other| (id, freq + other)))
            .collect();
    }
    result
}

pub fn literal_path(
    set: &IndexSet,
    corpus: &ViewCorpus,
    terms: &[String],
) -> (Vec<corpus::Hit>, Reads) {
    let visible = corpus.visible_ids();
    let mut reads = Reads::default();
    let mut parts = Vec::new();
    for term in terms {
        let (postings, dictionary) = set.literal_postings(term, &visible);
        reads.dictionary += dictionary;
        reads.postings += POSTING_BYTES * u64::try_from(postings.len()).unwrap_or(0);
        parts.push(
            postings
                .into_iter()
                .map(|posting| (posting.id, u64::from(posting.freq)))
                .collect(),
        );
    }
    (corpus::rank_frequencies(corpus, &intersect(parts)), reads)
}

pub fn borrow_path(
    set: &IndexSet,
    corpus: &ViewCorpus,
    terms: &[String],
) -> (Vec<corpus::Hit>, Reads, usize, usize, usize) {
    let visible = corpus.visible_ids();
    let mut reads = Reads::default();
    let mut parts = Vec::new();
    let mut fallbacks = 0usize;
    let mut prevented = 0usize;
    let mut proved = 0usize;
    for term in terms {
        let lookup: BorrowLookup = set.borrow_lookup(term, &corpus.grant, &visible);
        reads.entries += ENTRY_BYTES * lookup.candidates as u64;
        reads.verify_raw += lookup.meter.raw_bytes;
        reads.verify_pages += lookup.meter.pages;
        reads.refused += lookup.meter.refused;
        reads.refused_bytes += lookup.meter.refused_bytes;
        reads.collision_candidates += u64::try_from(lookup.candidates).unwrap_or(0);
        reads.collision_steps += u64::try_from(lookup.collisions).unwrap_or(0);
        if lookup.fallback {
            fallbacks += 1;
            reads.fallback += guarded_sequential(corpus.body_bytes());
            let scan = corpus::scan_term(corpus, term);
            if scan.is_empty() {
                proved += 1;
            } else {
                prevented += 1;
            }
            parts.push(scan);
        } else {
            reads.postings += POSTING_BYTES * u64::try_from(lookup.postings.len()).unwrap_or(0);
            parts.push(
                lookup
                    .postings
                    .into_iter()
                    .map(|posting| (posting.id, u64::from(posting.freq)))
                    .collect(),
            );
        }
    }
    (
        corpus::rank_frequencies(corpus, &intersect(parts)),
        reads,
        fallbacks,
        prevented,
        proved,
    )
}

pub fn ids(hits: &[corpus::Hit]) -> Vec<String> {
    hits.iter().map(|hit| hit.id.key()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parts_intersect_frequencies() {
        let first: BTreeMap<VersionId, u64> = [(
            VersionId {
                branch: 0,
                position: 1,
                ordinal: 0,
            },
            2,
        )]
        .into_iter()
        .collect();
        let second: BTreeMap<VersionId, u64> = [
            (
                VersionId {
                    branch: 0,
                    position: 1,
                    ordinal: 0,
                },
                3,
            ),
            (
                VersionId {
                    branch: 0,
                    position: 2,
                    ordinal: 0,
                },
                1,
            ),
        ]
        .into_iter()
        .collect();
        let merged = intersect(vec![first, second]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged.values().next().copied(), Some(5));
    }
}
