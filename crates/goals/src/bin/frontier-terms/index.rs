//! Literal dictionary versus borrowed word references over one immutable scope.

use crate::grant::Grant;
use crate::model::{History, Version, VersionId, words};
use std::collections::{BTreeMap, BTreeSet};

pub const POSTING_BYTES: u64 = 12;
pub const ENTRY_BYTES: u64 = 16;
pub const FINGERPRINT_BITS: u32 = 8;
pub const REP_PAGE_BYTES: u64 = 4160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Locator {
    pub id: VersionId,
    pub start: u32,
    pub end: u32,
}

impl Locator {
    pub fn len(&self) -> u64 {
        u64::from(self.end.saturating_sub(self.start))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Posting {
    pub id: VersionId,
    pub freq: u32,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub rep: Locator,
    pub postings: Vec<Posting>,
}

#[derive(Clone, Debug, Default)]
pub struct BorrowIndex {
    pub buckets: BTreeMap<u8, Vec<Entry>>,
}

#[derive(Clone, Debug, Default)]
pub struct LiteralIndex {
    pub terms: BTreeMap<String, Vec<Posting>>,
    pub literal_bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Source {
    docs: BTreeMap<VersionId, Version>,
}

#[derive(Clone, Debug, Default)]
pub struct Meter {
    pub raw_bytes: u64,
    pub pages: u64,
    pub refused: u64,
    pub refused_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Denied,
    OutsideCut,
    Erased,
    Missing,
}

impl Source {
    pub fn new(versions: impl IntoIterator<Item = Version>) -> Self {
        Self {
            docs: versions
                .into_iter()
                .map(|version| (version.id, version))
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    /// Structured lookup for deliberate shortcut witnesses only.
    pub fn version(&self, id: VersionId) -> Option<&Version> {
        self.docs.get(&id)
    }

    pub fn read<'a>(
        &'a self,
        locator: &Locator,
        grant: &Grant,
        visible: &BTreeSet<VersionId>,
        meter: &mut Meter,
    ) -> Result<&'a str, Refusal> {
        let Some(version) = self.docs.get(&locator.id) else {
            return Err(Refusal::Missing);
        };
        let state = grant.state(version.key);
        if !state.allowed()
            || !visible.contains(&locator.id)
            || grant.blocked.contains(&u32::from(version.id.branch))
        {
            meter.refused += 1;
            meter.refused_bytes += locator.len();
            return Err(match state {
                crate::grant::KeyState::Denied => Refusal::Denied,
                crate::grant::KeyState::Erased => Refusal::Erased,
                crate::grant::KeyState::Allowed => Refusal::OutsideCut,
            });
        }
        let text = version.text().ok_or(Refusal::Missing)?;
        let start = usize::try_from(locator.start).map_err(|_| Refusal::Missing)?;
        let end = usize::try_from(locator.end).map_err(|_| Refusal::Missing)?;
        let word = text.get(start..end).ok_or(Refusal::Missing)?;
        meter.raw_bytes += u64::try_from(word.len()).expect("bounded");
        meter.pages += 1;
        Ok(word)
    }
}

pub fn fingerprint(term: &str) -> u8 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in term.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash >> 56) as u8
}

#[derive(Clone, Debug, Default)]
pub struct IndexStats {
    pub versions: usize,
    pub documents: usize,
    pub terms: usize,
    pub postings: usize,
    pub literal_bytes: u64,
    pub collision_buckets: usize,
    pub colliding_terms: usize,
    pub max_bucket: usize,
    pub collision_pairs: u64,
}

impl IndexStats {
    pub fn literal_index_bytes(&self) -> u64 {
        self.literal_bytes
            + ENTRY_BYTES * u64::try_from(self.terms).unwrap_or(0)
            + POSTING_BYTES * u64::try_from(self.postings).unwrap_or(0)
    }

    pub fn borrow_index_bytes(&self) -> u64 {
        ENTRY_BYTES * u64::try_from(self.terms).unwrap_or(0)
            + POSTING_BYTES * u64::try_from(self.postings).unwrap_or(0)
    }

    pub fn saved_dictionary_bytes(&self) -> u64 {
        self.literal_bytes
    }
}

#[derive(Clone, Debug, Default)]
pub struct IndexSet {
    pub literal: LiteralIndex,
    pub borrow: BorrowIndex,
    pub source: Source,
    pub stats: IndexStats,
}

pub fn build(history: &History, branch: u16, limit: u64) -> Result<IndexSet, String> {
    let versions = history
        .branch_versions(branch, limit)
        .map_err(|error| error.to_string())?
        .into_iter()
        .cloned()
        .collect();
    Ok(build_versions(versions))
}

pub fn build_versions(versions: Vec<Version>) -> IndexSet {
    let mut literal = LiteralIndex::default();
    let mut borrow = BorrowIndex::default();
    let mut placed: BTreeMap<String, (u8, usize)> = BTreeMap::new();
    let mut documents = 0usize;
    for version in &versions {
        let Some(text) = version.text() else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        documents += 1;
        let mut per_doc: BTreeMap<String, (u32, u32, u32)> = BTreeMap::new();
        for word in words(text) {
            let slot = per_doc.entry(word.norm).or_insert((
                0,
                u32::try_from(word.start).unwrap_or(u32::MAX),
                u32::try_from(word.end).unwrap_or(u32::MAX),
            ));
            slot.0 += 1;
        }
        for (term, (freq, start, end)) in per_doc {
            let posting = Posting {
                id: version.id,
                freq,
            };
            let fingerprint = fingerprint(&term);
            literal.terms.entry(term.clone()).or_default().push(posting);
            match placed.get(&term) {
                Some((known, index)) => {
                    debug_assert_eq!(*known, fingerprint);
                    borrow.buckets.get_mut(known).expect("bucket exists")[*index]
                        .postings
                        .push(posting);
                }
                None => {
                    let entry_index = borrow.buckets.get(&fingerprint).map_or(0, Vec::len);
                    borrow.buckets.entry(fingerprint).or_default().push(Entry {
                        rep: Locator {
                            id: version.id,
                            start,
                            end,
                        },
                        postings: vec![posting],
                    });
                    literal.literal_bytes += u64::try_from(term.len()).expect("bounded");
                    placed.insert(term, (fingerprint, entry_index));
                }
            }
        }
    }
    for entries in borrow.buckets.values_mut() {
        for entry in entries {
            entry.postings.sort_unstable();
            entry.postings.dedup();
        }
    }
    for postings in literal.terms.values_mut() {
        postings.sort_unstable();
        postings.dedup();
    }
    let terms = literal.terms.len();
    let postings = literal.terms.values().map(Vec::len).sum();
    let literal_bytes = literal.literal_bytes;
    let mut collision_buckets = 0usize;
    let mut colliding_terms = 0usize;
    let mut max_bucket = 0usize;
    let mut collision_pairs = 0u64;
    for entries in borrow.buckets.values() {
        max_bucket = max_bucket.max(entries.len());
        if entries.len() > 1 {
            collision_buckets += 1;
            colliding_terms += entries.len();
            collision_pairs +=
                u64::try_from(entries.len() * (entries.len() - 1) / 2).unwrap_or(u64::MAX);
        }
    }
    IndexSet {
        literal,
        borrow,
        source: Source::new(versions.iter().cloned()),
        stats: IndexStats {
            versions: versions.len(),
            documents,
            terms,
            postings,
            literal_bytes,
            collision_buckets,
            colliding_terms,
            max_bucket,
            collision_pairs,
        },
    }
}

impl IndexSet {
    pub fn literal_postings(
        &self,
        term: &str,
        visible: &BTreeSet<VersionId>,
    ) -> (Vec<Posting>, u64) {
        match self.literal.terms.get(term) {
            Some(postings) => (
                postings
                    .iter()
                    .filter(|posting| visible.contains(&posting.id))
                    .copied()
                    .collect(),
                u64::try_from(term.len()).expect("bounded"),
            ),
            None => (Vec::new(), u64::try_from(term.len()).expect("bounded")),
        }
    }

    pub fn bucket(&self, term: &str) -> (u8, &[Entry]) {
        let fingerprint = fingerprint(term);
        (
            fingerprint,
            self.borrow
                .buckets
                .get(&fingerprint)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        )
    }

    pub fn borrow_lookup(
        &self,
        term: &str,
        grant: &Grant,
        visible: &BTreeSet<VersionId>,
    ) -> BorrowLookup {
        let (_, entries) = self.bucket(term);
        let candidates = entries.len();
        let mut meter = Meter::default();
        let mut verified = false;
        let mut postings = Vec::new();
        let mut collisions = 0;
        if !entries.is_empty() {
            for entry in entries {
                if let Ok(word) = self.source.read(&entry.rep, grant, visible, &mut meter) {
                    if !word.eq_ignore_ascii_case(term) {
                        collisions += 1;
                        continue;
                    }
                    verified = true;
                    postings = entry
                        .postings
                        .iter()
                        .filter(|posting| visible.contains(&posting.id))
                        .copied()
                        .collect();
                    break;
                }
            }
        }
        BorrowLookup {
            candidates,
            collisions,
            verified,
            postings,
            fallback: !verified,
            meter,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BorrowLookup {
    pub candidates: usize,
    pub collisions: usize,
    pub verified: bool,
    pub postings: Vec<Posting>,
    pub fallback: bool,
    pub meter: Meter,
}
