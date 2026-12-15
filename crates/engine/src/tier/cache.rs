//! Byte-bounded, two-segment recency for transient verification records.
use super::{Locator, TierReadMode};
use crate::{Result, StoreId};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

pub const DEFAULT_TIER_CACHE_BYTES: usize = 1024 * 1024;
pub const MAX_TIER_CACHE_BYTES: usize = 16 * 1024 * 1024;
const ENTRY_LIMIT: usize = 8192;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierCacheStatus {
    pub store_id: StoreId,
    pub mode: TierReadMode,
    pub budget_bytes: usize,
    pub protected_limit: usize,
    pub entry_limit: usize,
    pub resident_ranges: usize,
    pub resident_bytes: usize,
    pub protected_ranges: usize,
    pub protected_bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub admissions: u64,
    pub evictions: u64,
    pub promotions: u64,
    pub demotions: u64,
    pub oversized: u64,
    pub singletons: u64,
    pub races: u64,
    pub saved_bytes: u64,
    pub build_us: u64,
}

impl TierCacheStatus {
    pub(super) fn empty(store_id: StoreId, mode: TierReadMode) -> Self {
        Self {
            store_id,
            mode,
            budget_bytes: 0,
            protected_limit: 0,
            entry_limit: 0,
            resident_ranges: 0,
            resident_bytes: 0,
            protected_ranges: 0,
            protected_bytes: 0,
            hits: 0,
            misses: 0,
            admissions: 0,
            evictions: 0,
            promotions: 0,
            demotions: 0,
            oversized: 0,
            singletons: 0,
            races: 0,
            saved_bytes: 0,
            build_us: 0,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct CacheKey(pub [u8; 16], pub u64, pub Locator);

type Stamp = u128;
struct Entry {
    proof: Arc<[u8]>,
    stamp: Stamp,
    protected: bool,
}

// Per-binding eviction hints, never consulted for proof lookup or authentication.
#[derive(Default)]
struct Victims {
    by_end: BTreeMap<u64, Stamp>,
    by_age: BTreeMap<Stamp, u64>,
}

impl Victims {
    fn take(&mut self, end: u64) -> Option<Stamp> {
        let stamp = self.by_end.remove(&end)?;
        self.by_age.remove(&stamp);
        Some(stamp)
    }

    fn trim(&mut self, protected: usize) {
        while self.by_age.len() > protected {
            let (_, end) = self.by_age.pop_first().expect("nonempty victim list");
            self.by_end.remove(&end);
        }
    }
}

#[derive(Default)]
struct State {
    entries: BTreeMap<CacheKey, Entry>,
    probation: BTreeMap<Stamp, CacheKey>,
    protected: BTreeMap<Stamp, CacheKey>,
    victims: Victims,
    clock: Stamp,
    bytes: usize,
    protected_bytes: usize,
    hits: u64,
    misses: u64,
    admissions: u64,
    evictions: u64,
    promotions: u64,
    demotions: u64,
    oversized: u64,
    singletons: u64,
    races: u64,
    saved_bytes: u64,
    build_us: u64,
}

impl State {
    fn demote(&mut self) {
        let (_, key) = self
            .protected
            .pop_first()
            .expect("nonempty protected segment");
        let entry = self.entries.get_mut(&key).expect("protected proof");
        self.protected_bytes -= entry.proof.len();
        self.clock += 1;
        entry.stamp = self.clock;
        entry.protected = false;
        self.probation.insert(self.clock, key);
        self.demotions = self.demotions.saturating_add(1);
    }

    fn evict(&mut self, returned: Option<Stamp>) {
        let stale = self
            .protected
            .first_key_value()
            .is_some_and(|(&last, _)| returned.is_some_and(|evicted| last < evicted));
        let key = if stale || self.probation.is_empty() {
            self.protected.pop_first().expect("protected victim").1
        } else {
            self.probation.pop_first().expect("probation victim").1
        };
        let item = self.entries.remove(&key).expect("resident proof");
        if item.protected {
            self.protected_bytes -= item.proof.len();
            self.demotions = self.demotions.saturating_add(1);
        } else if !self.protected.is_empty() {
            self.clock += 1;
            self.victims.by_age.insert(self.clock, key.1);
            self.victims.by_end.insert(key.1, self.clock);
        }
        self.victims.trim(self.protected.len());
        self.bytes -= item.proof.len();
        self.evictions = self.evictions.saturating_add(1);
    }
}

pub(crate) struct ProofCache {
    budget: usize,
    protected_limit: usize,
    state: Mutex<State>,
}

impl ProofCache {
    pub(super) fn budget(&self) -> usize {
        self.budget
    }
    pub(super) fn new(budget: usize) -> Self {
        Self {
            budget,
            protected_limit: budget * 3 / 4,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn find(&self, key: CacheKey) -> Option<Arc<[u8]>> {
        self.state().entries.get(&key).map(|x| x.proof.clone())
    }

    // Record only after the selected bytes have passed verification.
    pub fn hit(&self, key: CacheKey, proof: &Arc<[u8]>, selected: usize) {
        let mut state = self.state();
        let s = &mut *state;
        s.hits = s.hits.saturating_add(1);
        s.saved_bytes = s
            .saved_bytes
            .saturating_add((key.2.len() - selected) as u64);
        let Some(entry) = s.entries.get_mut(&key) else {
            return;
        };
        if !Arc::ptr_eq(&entry.proof, proof) {
            return;
        }
        if entry.protected {
            s.protected.remove(&entry.stamp);
        } else {
            s.probation.remove(&entry.stamp);
            entry.protected = true;
            s.promotions = s.promotions.saturating_add(1);
            s.protected_bytes += proof.len();
        }
        s.clock += 1;
        entry.stamp = s.clock;
        s.protected.insert(s.clock, key);
        while s.protected_bytes > self.protected_limit {
            s.demote();
        }
        s.victims.trim(s.protected.len());
    }

    pub fn learn(
        &self,
        key: CacheKey,
        rows: usize,
        encoded: usize,
        build: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<()> {
        if rows == 1 || encoded > self.budget {
            let mut s = self.state();
            s.misses = s.misses.saturating_add(1);
            if rows == 1 {
                s.singletons = s.singletons.saturating_add(1);
            } else {
                s.oversized = s.oversized.saturating_add(1);
            }
            return Ok(());
        }
        let begin = Instant::now();
        let proof: Arc<[u8]> = build()?.into();
        let elapsed = u64::try_from(begin.elapsed().as_micros()).unwrap_or(u64::MAX);
        if proof.len() != encoded {
            return Err(crate::Error::Corrupt("tier proof size mismatch"));
        }
        let mut s = self.state();
        s.build_us = s.build_us.saturating_add(elapsed);
        s.misses = s.misses.saturating_add(1);
        if s.entries.contains_key(&key) {
            s.races = s.races.saturating_add(1);
            return Ok(());
        }
        let mut returned = s.victims.take(key.1);
        while s.bytes + encoded > self.budget || s.entries.len() >= ENTRY_LIMIT {
            s.evict(returned.take());
        }
        s.clock += 1;
        let stamp = s.clock;
        s.probation.insert(stamp, key);
        s.entries.insert(
            key,
            Entry {
                proof,
                stamp,
                protected: false,
            },
        );
        s.bytes += encoded;
        s.admissions = s.admissions.saturating_add(1);
        Ok(())
    }

    pub(super) fn status(&self, store_id: StoreId) -> TierCacheStatus {
        let s = self.state();
        TierCacheStatus {
            store_id,
            mode: TierReadMode::Auto,
            budget_bytes: self.budget,
            protected_limit: self.protected_limit,
            entry_limit: ENTRY_LIMIT,
            resident_ranges: s.entries.len(),
            resident_bytes: s.bytes,
            protected_ranges: s.protected.len(),
            protected_bytes: s.protected_bytes,
            hits: s.hits,
            misses: s.misses,
            admissions: s.admissions,
            evictions: s.evictions,
            promotions: s.promotions,
            demotions: s.demotions,
            oversized: s.oversized,
            singletons: s.singletons,
            races: s.races,
            saved_bytes: s.saved_bytes,
            build_us: s.build_us,
        }
    }
}

#[cfg(test)]
mod tests;
