//! Literal and fingerprint-reference postings with independent coverage proof.

use super::model::{Doc, DocId, Meter, Word, words};
use crate::canonical::digest_of;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const SIDE_POSITIONS: u64 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Posting {
    pub id: DocId,
    pub freq: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Locator {
    pub id: DocId,
    pub start: usize,
    pub end: usize,
}

impl Locator {
    pub(crate) fn len(self) -> u64 {
        u64::try_from(self.end.saturating_sub(self.start)).unwrap_or(u64::MAX)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub rep: Locator,
    pub postings: Vec<Posting>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverageState {
    Valid,
    Corrupted,
    Stale,
}

#[derive(Clone, Debug)]
pub(crate) struct Index {
    pub through: u64,
    pub literal: BTreeMap<String, Vec<Posting>>,
    pub borrow: BTreeMap<u8, Vec<Entry>>,
    pub covered: BTreeMap<DocId, BTreeSet<String>>,
    pub coverage_digest: String,
    pub index_digest: String,
    pub dictionary_available: bool,
}

fn fingerprint(term: &str) -> u8 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in term.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash >> 56) as u8
}

fn coverage_rows(covered: &BTreeMap<DocId, BTreeSet<String>>) -> Vec<(String, Vec<String>)> {
    covered
        .iter()
        .map(|(id, terms)| (id.label(), terms.iter().cloned().collect()))
        .collect()
}

pub(crate) fn coverage_digest(through: u64, covered: &BTreeMap<DocId, BTreeSet<String>>) -> String {
    digest_of(&(through, coverage_rows(covered))).expect("canonical coverage rows")
}

fn index_digest(
    through: u64,
    literal: &BTreeMap<String, Vec<Posting>>,
    borrow: &BTreeMap<u8, Vec<Entry>>,
) -> String {
    type List = (String, Vec<(String, u64)>);
    let literal_rows: Vec<List> = literal
        .iter()
        .map(|(term, postings)| {
            (
                term.clone(),
                postings
                    .iter()
                    .map(|posting| (posting.id.label(), posting.freq))
                    .collect(),
            )
        })
        .collect();
    let borrow_rows: Vec<(u8, Vec<List>)> = borrow
        .iter()
        .map(|(bits, entries)| {
            (
                *bits,
                entries
                    .iter()
                    .map(|entry| {
                        (
                            format!(
                                "{}:{}:{}",
                                entry.rep.id.label(),
                                entry.rep.start,
                                entry.rep.end
                            ),
                            entry
                                .postings
                                .iter()
                                .map(|posting| (posting.id.label(), posting.freq))
                                .collect(),
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    digest_of(&(through, literal_rows, borrow_rows)).expect("canonical index rows")
}

impl Index {
    pub(crate) fn build(docs: &[Doc], through: u64) -> Self {
        let mut selected: Vec<&Doc> = docs
            .iter()
            .filter(|doc| doc.id.position <= through)
            .collect();
        selected.sort_by_key(|doc| doc.id);
        let mut literal: BTreeMap<String, Vec<Posting>> = BTreeMap::new();
        let mut borrow: BTreeMap<u8, Vec<Entry>> = BTreeMap::new();
        let mut covered: BTreeMap<DocId, BTreeSet<String>> = BTreeMap::new();
        let mut placed: BTreeMap<String, (u8, usize)> = BTreeMap::new();
        for doc in selected {
            let mut per_doc: BTreeMap<String, (u64, Locator)> = BTreeMap::new();
            for Word { start, end, norm } in words(&doc.text) {
                let locator = Locator {
                    id: doc.id,
                    start,
                    end,
                };
                let slot = per_doc.entry(norm).or_insert((0, locator));
                if slot.0 == 0 {
                    slot.1 = locator;
                }
                slot.0 += 1;
            }
            let terms: BTreeSet<String> = per_doc.keys().cloned().collect();
            for (term, (freq, locator)) in per_doc {
                let posting = Posting { id: doc.id, freq };
                literal.entry(term.clone()).or_default().push(posting);
                let bits = fingerprint(&term);
                match placed.get(&term) {
                    Some((known, slot)) => {
                        let bucket = borrow.get_mut(known).expect("placed bucket");
                        bucket[*slot].postings.push(posting);
                    }
                    None => {
                        let slot = borrow.get(&bits).map_or(0, |entries| entries.len());
                        borrow.entry(bits).or_default().push(Entry {
                            rep: locator,
                            postings: vec![posting],
                        });
                        placed.insert(term, (bits, slot));
                    }
                }
            }
            covered.insert(doc.id, terms);
        }
        for postings in literal.values_mut() {
            postings.sort_unstable_by_key(|posting| posting.id);
        }
        for entries in borrow.values_mut() {
            for entry in entries {
                entry.postings.sort_unstable_by_key(|posting| posting.id);
            }
        }
        let coverage = coverage_digest(through, &covered);
        let index = index_digest(through, &literal, &borrow);
        Self {
            through,
            literal,
            borrow,
            covered,
            coverage_digest: coverage,
            index_digest: index,
            dictionary_available: true,
        }
    }

    pub(crate) fn bucket(&self, term: &str) -> &[Entry] {
        match self.borrow.get(&fingerprint(term)) {
            Some(entries) => entries.as_slice(),
            None => &[],
        }
    }

    pub(crate) fn verify(&self, docs: &[Doc], visible: u64, meter: &mut Meter) -> CoverageState {
        if self.through > visible {
            return CoverageState::Stale;
        }
        let mut docs_counted = 0u64;
        let mut bytes = 0u64;
        for doc in docs {
            if doc.id.position <= self.through {
                docs_counted += 1;
                bytes = bytes.saturating_add(u64::try_from(doc.text.len()).unwrap_or(u64::MAX));
            }
        }
        meter.coverage_rebuild_docs = meter.coverage_rebuild_docs.saturating_add(docs_counted);
        meter.coverage_rebuild_bytes = meter.coverage_rebuild_bytes.saturating_add(bytes);
        let expected = Self::build(docs, self.through);
        if self.covered != expected.covered
            || self.literal != expected.literal
            || self.borrow != expected.borrow
            || self.coverage_digest != expected.coverage_digest
            || self.index_digest != expected.index_digest
        {
            let max_covered = self.covered.keys().map(|id| id.position).max().unwrap_or(0);
            let max_expected = expected
                .covered
                .keys()
                .map(|id| id.position)
                .max()
                .unwrap_or(0);
            if max_covered < max_expected {
                return CoverageState::Stale;
            }
            return CoverageState::Corrupted;
        }
        CoverageState::Valid
    }
}
