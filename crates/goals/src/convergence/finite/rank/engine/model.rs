//! Small immutable documents, authority, ranking and diagnostic meters.

use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub(crate) struct DocId {
    pub position: u64,
    pub ordinal: usize,
    pub key: u8,
}

impl DocId {
    pub(crate) fn label(self) -> String {
        format!("{}.{}.{}", self.position, self.ordinal, self.key)
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Doc {
    pub id: DocId,
    pub text: String,
    pub tokens: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Word {
    pub start: usize,
    pub end: usize,
    pub norm: String,
}

pub(crate) fn words(text: &str) -> Vec<Word> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while at < bytes.len() && !bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if start < at {
            out.push(Word {
                start,
                end: at,
                norm: text[start..at].to_ascii_lowercase(),
            });
        }
    }
    out
}

pub(crate) fn token_count(text: &str) -> u64 {
    u64::try_from(text.split_ascii_whitespace().count()).unwrap_or(u64::MAX)
}

pub(crate) fn vocab(docs: &[Doc]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for doc in docs {
        for word in words(&doc.text) {
            out.insert(word.norm);
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Authority {
    pub denied_keys: BTreeSet<u8>,
    pub withheld: BTreeSet<DocId>,
    pub scan: bool,
}

impl Authority {
    pub(crate) fn all() -> Self {
        Self {
            denied_keys: BTreeSet::new(),
            withheld: BTreeSet::new(),
            scan: true,
        }
    }

    pub(crate) fn allows(&self, id: DocId) -> bool {
        !self.denied_keys.contains(&id.key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Via {
    Indexed,
    SuffixIndexed,
    FallbackScan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RefusalKind {
    Denied,
    Withheld,
    UnavailableDictionary,
    MissingCoverage,
    CorruptedCoverage,
    StaleCoverage,
    UnverifiedWord,
    Collision,
    MissingRepresentative,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub id: DocId,
    pub key: u8,
    pub freq: u64,
    pub len: u64,
    pub num: u128,
    pub den: u128,
    pub ppm: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Answered {
        hits: Vec<Hit>,
        via: Via,
        refused: Vec<RefusalKind>,
    },
    Denied(&'static str),
    Unavailable(&'static str),
}

impl Outcome {
    pub(crate) fn hits(&self) -> Option<&[Hit]> {
        match self {
            Self::Answered { hits, .. } => Some(hits),
            Self::Denied(_) | Self::Unavailable(_) => None,
        }
    }

    pub(crate) fn same_answer(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Answered { hits: left, .. }, Self::Answered { hits: right, .. }) => {
                left == right
            }
            (Self::Denied(left), Self::Denied(right)) => left == right,
            (Self::Unavailable(left), Self::Unavailable(right)) => left == right,
            _ => false,
        }
    }
}

pub(crate) fn rank_frequencies(
    docs: &[Doc],
    frequencies: &BTreeMap<DocId, u64>,
    n: u64,
    total: u64,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    for doc in docs {
        let Some(&freq) = frequencies.get(&doc.id) else {
            continue;
        };
        if freq == 0 {
            continue;
        }
        let weighted = 4 * u128::from(freq) * u128::from(total);
        let den = weighted + u128::from(total) + 3 * u128::from(doc.tokens) * u128::from(n);
        if den == 0 {
            continue;
        }
        hits.push(Hit {
            id: doc.id,
            key: doc.id.key,
            freq,
            len: doc.tokens,
            num: weighted,
            den,
            ppm: u64::try_from(weighted * 1_000_000 / den).unwrap_or(u64::MAX),
        });
    }
    hits.sort_by(|left, right| {
        let left_score = left.num * right.den;
        let right_score = right.num * left.den;
        right_score
            .cmp(&left_score)
            .then_with(|| left.key.cmp(&right.key))
            .then_with(|| left.id.cmp(&right.id))
    });
    hits
}

pub(crate) fn hits_digest(hits: &[Hit]) -> String {
    let rows: Vec<(String, u8, u64, u64, u64)> = hits
        .iter()
        .map(|hit| (hit.id.label(), hit.key, hit.freq, hit.len, hit.ppm))
        .collect();
    crate::canonical::digest_of(&rows).unwrap_or_default()
}

pub(crate) fn tie_groups(hits: &[Hit]) -> u64 {
    let mut count = 0u64;
    for pair in hits.windows(2) {
        if pair[0].num * pair[1].den == pair[1].num * pair[0].den {
            count += 1;
        }
    }
    count
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Meter {
    pub queries: u64,
    pub answered: u64,
    pub indexed_answers: u64,
    pub suffix_answers: u64,
    pub fallback_answers: u64,
    pub oracle_matches: u64,
    pub mismatches: u64,
    pub genesis_queries: u64,
    pub fresh_queries: u64,
    pub bounded_suffix_queries: u64,
    pub eight_position_suffix_queries: u64,
    pub absent_queries: u64,
    pub conjunction_queries: u64,
    pub ties_seen: u64,
    pub refused_representatives: u64,
    pub denied_refusals: u64,
    pub withheld_refusals: u64,
    pub denied_bytes_not_read: u64,
    pub withheld_bytes_not_read: u64,
    pub unavailable_dictionary: u64,
    pub missing_coverage: u64,
    pub corrupted_coverage: u64,
    pub stale_coverage: u64,
    pub unverified_words: u64,
    pub collision_refusals: u64,
    pub representative_checks: u64,
    pub representative_bytes: u64,
    pub coverage_rebuild_docs: u64,
    pub coverage_rebuild_bytes: u64,
    pub scan_docs: u64,
    pub scan_bytes: u64,
    pub suffix_docs: u64,
    pub suffix_bytes: u64,
    pub suffix_positions: u64,
    pub unavailable_outcomes: u64,
    pub denied_outcomes: u64,
    pub missing_authority: u64,
    pub control_missing_posting_detected: u64,
    pub control_corrupted_coverage_detected: u64,
    pub control_lost_coverage_detected: u64,
    pub control_without_fallback_mismatches: u64,
    pub control_stale_suffix_without_scan_mismatches: u64,
    pub control_withheld_representatives: u64,
    pub control_denied_representatives: u64,
    pub control_unavailable_dictionary: u64,
    pub control_missing_authority: u64,
}

impl Meter {
    pub(crate) fn merge(&mut self, other: &Self) {
        macro_rules! sum {
            ($($field:ident),* $(,)?) => {
                $(self.$field = self.$field.saturating_add(other.$field);)*
            };
        }
        sum!(
            queries,
            answered,
            indexed_answers,
            suffix_answers,
            fallback_answers,
            oracle_matches,
            mismatches,
            genesis_queries,
            fresh_queries,
            bounded_suffix_queries,
            eight_position_suffix_queries,
            absent_queries,
            conjunction_queries,
            ties_seen,
            refused_representatives,
            denied_refusals,
            withheld_refusals,
            denied_bytes_not_read,
            withheld_bytes_not_read,
            unavailable_dictionary,
            missing_coverage,
            corrupted_coverage,
            stale_coverage,
            unverified_words,
            collision_refusals,
            representative_checks,
            representative_bytes,
            coverage_rebuild_docs,
            coverage_rebuild_bytes,
            scan_docs,
            scan_bytes,
            suffix_docs,
            suffix_bytes,
            suffix_positions,
            unavailable_outcomes,
            denied_outcomes,
            missing_authority,
            control_missing_posting_detected,
            control_corrupted_coverage_detected,
            control_lost_coverage_detected,
            control_without_fallback_mismatches,
            control_stale_suffix_without_scan_mismatches,
            control_withheld_representatives,
            control_denied_representatives,
            control_unavailable_dictionary,
            control_missing_authority,
        );
    }

    pub(crate) fn text_bytes_examined(&self) -> u64 {
        self.coverage_rebuild_bytes
            .saturating_add(self.representative_bytes)
            .saturating_add(self.scan_bytes)
            .saturating_add(self.suffix_bytes)
    }
}
