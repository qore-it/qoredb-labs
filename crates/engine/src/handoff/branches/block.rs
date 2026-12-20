//! Immutable inverted block for one eight-key tile: per-key metadata, sorted
//! key/frequency postings and cached live corpus statistics.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Document, Edit, Error, Plan};

use crate::VersionId;

/// Keys per tile; the branch directory addresses a block by `key / 8`.
const TILE: u8 = 8;
/// Reserved key, never present in a block.
const RESERVED: u8 = u8::MAX;

/// Lowercase ASCII whitespace tokens. Indexing and every text query share this form.
pub(super) fn tokenize(text: &str) -> Vec<String> {
    text.split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

fn tile_of(key: u8) -> Option<u8> {
    if key == RESERVED {
        None
    } else {
        Some(key / TILE)
    }
}

/// Latest indexed version of one key. `length == None` iff the effective
/// version is deleted; a zero length is a live empty document.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Meta {
    pub id: VersionId,
    pub previous: Option<VersionId>,
    pub time: i64,
    pub length: Option<u32>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Block {
    tile: Option<u8>,
    docs: BTreeMap<u8, Meta>,
    terms: BTreeMap<String, Vec<(u8, u32)>>,
    live: u64,
    length: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    frontier: bool,
}

impl Block {
    pub(super) fn valid_shape(&self) -> bool {
        !self.frontier || self.terms.is_empty()
    }

    /// Occupied key rows, tombstones included.
    pub(super) fn rows(&self) -> usize {
        self.docs.len()
    }

    /// Distinct term-key postings.
    pub(super) fn posting_count(&self) -> usize {
        self.terms.values().map(Vec::len).sum()
    }

    pub(super) fn redact(&mut self, erased: &BTreeSet<u8>) {
        if erased.is_empty() {
            return;
        }
        for key in erased {
            if let Some(meta) = self.docs.get_mut(key) {
                meta.length = None;
            }
        }
        self.terms.retain(|_, postings| {
            postings.retain(|(key, _)| !erased.contains(key));
            !postings.is_empty()
        });
        self.refresh();
    }

    fn apply(&mut self, patch: &Patch) -> std::result::Result<(), Error> {
        if patch.docs.is_empty() {
            return Ok(());
        }
        let Some(tile) = patch.tile else {
            return Err(Error::Invalid);
        };
        match self.tile {
            None => self.tile = Some(tile),
            Some(known) if known != tile => return Err(Error::Invalid),
            Some(_) => {}
        }
        self.terms.retain(|_, postings| {
            postings.retain(|&(key, _)| !patch.docs.contains_key(&key));
            !postings.is_empty()
        });
        for (key, meta) in &patch.docs {
            self.docs.insert(*key, *meta);
        }
        for (term, postings) in &patch.terms {
            match self.terms.get_mut(term) {
                Some(target) => merge_postings(target, postings),
                None => {
                    self.terms.insert(term.clone(), postings.clone());
                }
            }
        }
        self.refresh();
        Ok(())
    }

    fn refresh(&mut self) {
        let mut live = 0u64;
        let mut length = 0u64;
        for meta in self.docs.values() {
            if let Some(len) = meta.length {
                live += 1;
                length += u64::from(len);
            }
        }
        self.live = live;
        self.length = length;
    }
}

fn merge_postings(target: &mut Vec<(u8, u32)>, extra: &[(u8, u32)]) {
    for &(key, freq) in extra {
        match target.binary_search_by_key(&key, |&(k, _)| k) {
            Ok(index) => target[index] = (key, freq),
            Err(index) => target.insert(index, (key, freq)),
        }
    }
}

/// Coalesced write set for the keys a single update touches.
#[derive(Default)]
struct Patch {
    tile: Option<u8>,
    docs: BTreeMap<u8, Meta>,
    terms: BTreeMap<String, Vec<(u8, u32)>>,
}

impl Patch {
    fn from_documents(updates: &[Document], frontier: bool) -> std::result::Result<Self, Error> {
        let mut patch = Self::default();
        for document in updates {
            // A refused write changed nothing, so it owns no index row.
            if matches!(document.edit, Edit::Denied) {
                continue;
            }
            let tile = tile_of(document.key).ok_or(Error::Invalid)?;
            match patch.tile {
                None => patch.tile = Some(tile),
                Some(known) if known == tile => {}
                Some(_) => return Err(Error::Invalid),
            }
            if patch.docs.contains_key(&document.key) {
                patch.remove_key(document.key);
            }
            let meta = Meta {
                id: document.id,
                previous: document.previous,
                time: document.time,
                length: None,
            };
            match &document.edit {
                Edit::Put(text) | Edit::Restore(text) => {
                    let tokens = (!frontier).then(|| tokenize(text));
                    let count = tokens
                        .as_ref()
                        .map_or_else(|| text.split_ascii_whitespace().count(), Vec::len);
                    let length = u32::try_from(count).map_err(|_| Error::Limit)?;
                    patch.docs.insert(
                        document.key,
                        Meta {
                            length: Some(length),
                            ..meta
                        },
                    );
                    let Some(tokens) = tokens else {
                        continue;
                    };
                    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
                    for token in tokens {
                        let count = counts.entry(token).or_insert(0);
                        *count = count.saturating_add(1);
                    }
                    for (term, freq) in counts {
                        patch
                            .terms
                            .entry(term)
                            .or_default()
                            .push((document.key, freq));
                    }
                }
                // An erased edit leaves no live text for the key.
                Edit::Delete(_) | Edit::Erased => {
                    patch.docs.insert(document.key, meta);
                }
                Edit::Denied => unreachable!("refused writes are skipped above"),
            }
        }
        for postings in patch.terms.values_mut() {
            postings.sort_unstable_by_key(|&(key, _)| key);
        }
        Ok(patch)
    }

    fn from_block(block: &Block) -> Self {
        Self {
            tile: block.tile,
            docs: block.docs.clone(),
            terms: block.terms.clone(),
        }
    }

    fn remove_key(&mut self, key: u8) {
        self.docs.remove(&key);
        self.terms.retain(|_, postings| {
            postings.retain(|&(k, _)| k != key);
            !postings.is_empty()
        });
    }
}

/// A shared immutable base plus at most one coalesced private override.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Layers {
    pub base: Block,
    pub delta: Block,
}

impl Layers {
    pub(super) fn has_postings(&self) -> bool {
        !self.base.frontier && !self.delta.frontier
    }

    pub(super) fn omit_postings(&mut self) {
        for block in [&mut self.base, &mut self.delta] {
            block.terms.clear();
            block.frontier = true;
        }
    }

    /// Effective latest metadata for a key, tombstones included.
    pub(super) fn get(&self, key: u8) -> Option<Meta> {
        if let Some(meta) = self.delta.docs.get(&key) {
            return Some(*meta);
        }
        self.base.docs.get(&key).copied()
    }

    /// Effective latest view of every occupied key, tombstones included.
    pub(super) fn entries(&self) -> std::collections::BTreeMap<u8, Meta> {
        let mut entries = self.base.docs.clone();
        entries.extend(self.delta.docs.iter().map(|(key, meta)| (*key, *meta)));
        entries
    }

    /// `true` replaces the base; otherwise retain it with the new override.
    pub(super) fn update(
        &self,
        plan: Plan,
        updates: &[Document],
        heat: u64,
    ) -> std::result::Result<(bool, Block), Error> {
        let frontier = !self.has_postings();
        let patch = Patch::from_documents(updates, frontier)?;
        let mut tile: Option<u8> = None;
        for next in [self.base.tile, self.delta.tile, patch.tile]
            .into_iter()
            .flatten()
        {
            match tile {
                None => tile = Some(next),
                Some(known) if known == next => {}
                Some(_) => return Err(Error::Invalid),
            }
        }
        let mut override_keys: BTreeSet<u8> = self.delta.docs.keys().copied().collect();
        override_keys.extend(patch.docs.keys().copied());
        let mut occupied: BTreeSet<u8> = self.base.docs.keys().copied().collect();
        occupied.extend(override_keys.iter().copied());
        // Rows a complete block would add beyond the override for this update.
        let extra = occupied.len().saturating_sub(override_keys.len());
        let full = self.base.docs.is_empty()
            || plan == Plan::Roots
            || extra == 0
            || (plan == Plan::Adaptive && heat > extra as u64);
        if full {
            let mut base = self.base.clone();
            base.apply(&Patch::from_block(&self.delta))?;
            base.apply(&patch)?;
            if frontier {
                base.terms.clear();
                base.frontier = true;
            }
            Ok((true, base))
        } else {
            let mut delta = self.delta.clone();
            delta.apply(&patch)?;
            if frontier {
                delta.terms.clear();
                delta.frontier = true;
            }
            Ok((false, delta))
        }
    }

    /// Live `(N, L)` after `hidden` keys, then matching `(key, meta, frequency)`
    /// for the conjunction of distinct terms. Base postings for any key the
    /// override names are ignored, tombstone or not.
    pub(super) fn matching(
        &self,
        terms: &std::collections::BTreeSet<String>,
        hidden: &std::collections::BTreeSet<u8>,
    ) -> (u64, u64, Vec<(u8, Meta, u32)>) {
        let (n, l) = self.visible(hidden);
        let mut wanted: BTreeSet<String> = BTreeSet::new();
        for term in terms {
            let term = term.trim_ascii().to_ascii_lowercase();
            if !term.is_empty() {
                wanted.insert(term);
            }
        }
        let mut matches = Vec::new();
        if wanted.is_empty() {
            return (n, l, matches);
        }
        let mut candidates: BTreeMap<u8, u32> = BTreeMap::new();
        for (index, term) in wanted.iter().enumerate() {
            let hits = self.term_hits(term, hidden);
            if index == 0 {
                candidates = hits;
            } else {
                let mut narrowed: BTreeMap<u8, u32> = BTreeMap::new();
                for (key, freq) in candidates {
                    if let Some(other) = hits.get(&key) {
                        narrowed.insert(key, freq.saturating_add(*other));
                    }
                }
                candidates = narrowed;
            }
            if candidates.is_empty() {
                break;
            }
        }
        for (key, freq) in candidates {
            if let Some(meta) = self.get(key)
                && meta.length.is_some()
            {
                matches.push((key, meta, freq));
            }
        }
        (n, l, matches)
    }

    fn visible(&self, hidden: &BTreeSet<u8>) -> (u64, u64) {
        let mut shadowed = 0u64;
        let mut shadowed_length = 0u64;
        for key in self.delta.docs.keys() {
            if let Some(meta) = self.base.docs.get(key)
                && let Some(len) = meta.length
            {
                shadowed += 1;
                shadowed_length += u64::from(len);
            }
        }
        let mut n = self.base.live.saturating_sub(shadowed) + self.delta.live;
        let mut l = self.base.length.saturating_sub(shadowed_length) + self.delta.length;
        for key in hidden {
            if let Some(meta) = self.get(*key)
                && let Some(len) = meta.length
            {
                n = n.saturating_sub(1);
                l = l.saturating_sub(u64::from(len));
            }
        }
        (n, l)
    }

    /// Effective postings for one term, touching only keys that can match.
    fn term_hits(&self, term: &str, hidden: &BTreeSet<u8>) -> BTreeMap<u8, u32> {
        let mut hits = BTreeMap::new();
        if let Some(postings) = self.base.terms.get(term) {
            for &(key, freq) in postings {
                if self.delta.docs.contains_key(&key) || hidden.contains(&key) {
                    continue;
                }
                if self
                    .base
                    .docs
                    .get(&key)
                    .and_then(|meta| meta.length)
                    .is_some()
                {
                    hits.insert(key, freq);
                }
            }
        }
        if let Some(postings) = self.delta.terms.get(term) {
            for &(key, freq) in postings {
                if hidden.contains(&key) {
                    continue;
                }
                if self
                    .delta
                    .docs
                    .get(&key)
                    .and_then(|meta| meta.length)
                    .is_some()
                {
                    hits.insert(key, freq);
                }
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests;
