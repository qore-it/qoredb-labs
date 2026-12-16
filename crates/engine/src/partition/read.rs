//! Resolve at most one predecessor, using the same snapshot and range key.
use super::*;
use crate::tier::ProofSource;

#[derive(Clone, Copy)]
struct Lookup {
    key: u64,
    seq: u64,
    sparse: bool,
    anchor: bool,
}

impl Stored {
    fn external(bytes: Vec<u8>) -> Self {
        Self {
            span: 0..bytes.len(),
            raw: Raw::External(bytes.into()),
        }
    }
}

impl Sealed {
    pub(super) fn lookup(&self, seq: u64, sparse: bool) -> Result<Stored> {
        let (key, raw) = self
            .packs
            .range(seq..)
            .storage()?
            .next()
            .transpose()
            .storage()?
            .ok_or(Error::Corrupt("missing partition"))?;
        self.load(
            Lookup {
                key: key.value(),
                seq,
                sparse,
                anchor: false,
            },
            raw,
        )
    }

    fn load(&self, q: Lookup, raw: AccessGuard<'static, &'static [u8]>) -> Result<Stored> {
        let routes = &self.routes;
        if q.sparse
            && let Some(external) = routes.external
            && q.seq <= external.through
            && let Some(tier) = &self.tier
            && tier.mode() != crate::TierReadMode::Whole
        {
            if let Some(indexed) = routes.indexed
                && q.seq <= indexed.through
            {
                if q.key > indexed.through {
                    return Err(Error::Corrupt("missing tier frame route"));
                }
                let entry = proof::Entry::parse(routes, q.key, raw.value())?;
                return self.proven(q, tier, &entry, None);
            }
            if q.key > external.through {
                return Err(Error::Corrupt("missing external tier route"));
            }
            if let Some(cache) = tier.cache()
                && !self.has_loaded(q.key)
            {
                return self.adaptive(tier, cache, q, raw.value());
            }
        }
        let raw = self.resolve(q.key, raw)?;
        let span = routes.directory(q.key, raw.value())?.span(q.seq)?;
        self.separate(q, Stored { raw, span })
    }

    fn separate(&self, q: Lookup, stored: Stored) -> Result<Stored> {
        if q.anchor {
            return Ok(stored);
        }
        self.expand(q.seq, stored, |prior| {
            let record = self
                .packs
                .get(q.key)
                .storage()?
                .ok_or(Error::Corrupt("missing anchor range"))?;
            self.load(
                Lookup {
                    seq: prior,
                    anchor: true,
                    ..q
                },
                record,
            )
        })
    }

    fn expand<T: AsRef<[u8]>>(
        &self,
        seq: u64,
        stored: Stored,
        anchor: impl FnOnce(u64) -> Result<T>,
    ) -> Result<Stored> {
        check_codec(stored.value(), Some(&self.routes))?;
        if self.routes.packed
            && let Some(bytes) =
                crate::frame::resolve(stored.value(), self.routes.sealed.id, seq, anchor)?
        {
            return Ok(Stored::external(bytes));
        }
        Ok(stored)
    }

    fn proven(
        &self,
        q: Lookup,
        tier: &Tier,
        entry: &proof::Entry<'_>,
        cached: Option<(&ProofCache, CacheKey, &Arc<[u8]>)>,
    ) -> Result<Stored> {
        let source = if cached.is_some() {
            ProofSource::Cache
        } else {
            ProofSource::Catalog
        };
        let bytes = entry.point(tier, q.seq, source, q.anchor)?;
        let mut selected = bytes.len();
        let stored = Stored::external(bytes);
        let hit = |n| {
            if let Some((cache, index, proof)) = cached {
                cache.hit(index, proof, n)
            }
        };
        if !tier.shared_proofs() || q.anchor {
            hit(selected);
            return self.separate(q, stored);
        }
        // The entry borrows this lookup's guard, never a later range or cache lookup.
        let result = self.expand(q.seq, stored, |prior| {
            let bytes = entry.point(tier, prior, ProofSource::Reuse, true)?;
            selected += bytes.len();
            Ok(bytes)
        })?;
        hit(selected);
        Ok(result)
    }

    fn has_loaded(&self, key: u64) -> bool {
        self.last
            .borrow()
            .as_ref()
            .is_some_and(|(cached, _)| *cached == key)
    }

    fn adaptive(
        &self,
        tier: &Tier,
        cache: &ProofCache,
        q: Lookup,
        record: &[u8],
    ) -> Result<Stored> {
        let loc = Locator::decode(record)?;
        self.routes.check_locator(q.key, loc)?;
        let id = self.routes.sealed.id;
        let index = CacheKey(id.0, q.key, loc);
        if let Some(proof) = cache.find(index) {
            let entry = proof::Entry::cached(id, q.key, loc, &proof)?;
            return self.proven(q, tier, &entry, Some((cache, index, &proof)));
        }
        let bytes: Arc<[u8]> = tier.read(loc)?.into();
        let dir = self.routes.directory(q.key, &bytes)?;
        let span = dir.span(q.seq)?;
        let rows = (q.key - dir.first + 1) as usize;
        cache.learn(index, rows, proof::record_bytes(rows), || {
            proof::build(loc, &bytes, &dir)
        })?;
        self.last.replace(Some((q.key, bytes.clone())));
        self.separate(
            q,
            Stored {
                raw: Raw::External(bytes),
                span,
            },
        )
    }
}
