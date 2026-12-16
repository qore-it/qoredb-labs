//! Charge a proof source and its verified span together.
use super::{Arc, Handle, Store, Tier, TierReadMode};
use crate::{Error, Result, StoreId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
pub(crate) enum ProofSource {
    Catalog,
    Cache,
    Reuse,
}

pub(crate) struct ProofUse {
    pub source: ProofSource,
    pub bytes: u64,
    pub anchor: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ReadCounts {
    pub whole_reads: u64,
    pub whole_bytes: u64,
    pub frame_reads: u64,
    pub frame_bytes: u64,
    catalog_lookups: u64,
    catalog_bytes: u64,
    cache_lookups: u64,
    cache_bytes: u64,
    anchor_reads: u64,
    anchor_bytes: u64,
    reuses: u64,
    reused_bytes: u64,
}

impl ReadCounts {
    pub(super) fn frame(&mut self, proof: ProofUse, length: u64) {
        self.frame_reads = self.frame_reads.saturating_add(1);
        self.frame_bytes = self.frame_bytes.saturating_add(length);
        if proof.anchor {
            self.anchor_reads = self.anchor_reads.saturating_add(1);
            self.anchor_bytes = self.anchor_bytes.saturating_add(length);
        }
        let (reads, bytes) = match proof.source {
            ProofSource::Catalog => (&mut self.catalog_lookups, &mut self.catalog_bytes),
            ProofSource::Cache => (&mut self.cache_lookups, &mut self.cache_bytes),
            ProofSource::Reuse => (&mut self.reuses, &mut self.reused_bytes),
        };
        *reads = reads.saturating_add(1);
        *bytes = bytes.saturating_add(proof.bytes);
    }

    pub fn since(self, b: Self) -> Self {
        Self {
            whole_reads: self.whole_reads - b.whole_reads,
            whole_bytes: self.whole_bytes - b.whole_bytes,
            frame_reads: self.frame_reads - b.frame_reads,
            frame_bytes: self.frame_bytes - b.frame_bytes,
            catalog_lookups: self.catalog_lookups - b.catalog_lookups,
            catalog_bytes: self.catalog_bytes - b.catalog_bytes,
            cache_lookups: self.cache_lookups - b.cache_lookups,
            cache_bytes: self.cache_bytes - b.cache_bytes,
            anchor_reads: self.anchor_reads - b.anchor_reads,
            anchor_bytes: self.anchor_bytes - b.anchor_bytes,
            reuses: self.reuses - b.reuses,
            reused_bytes: self.reused_bytes - b.reused_bytes,
        }
    }
}

/// Verified sparse reads. Proof bytes count complete records including the locator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierProofStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub through: u64,
    pub mode: TierReadMode,
    pub shared: bool,
    pub catalog_lookups: u64,
    pub catalog_bytes: u64,
    pub cache_lookups: u64,
    pub cache_bytes: u64,
    pub frame_reads: u64,
    pub frame_bytes: u64,
    pub anchor_reads: u64,
    pub anchor_bytes: u64,
    pub reuses: u64,
    pub reused_bytes: u64,
}

impl Tier {
    pub(crate) fn shared_proofs(&self) -> bool {
        self.0.shared
    }
}

impl Store {
    /// Allow one sparse read to use its validated directory for the anchor too.
    pub fn with_shared_proofs(mut self) -> Result<Self> {
        if self.tier_read_mode() == TierReadMode::Whole {
            return Err(Error::Invalid(
                "shared proofs require frame or auto tier reads",
            ));
        }
        let tier = self
            .tier
            .as_mut()
            .ok_or(Error::Invalid("shared proofs require a bound tier"))?;
        tier.0 = Arc::new(Handle {
            shared: true,
            ..(*tier.0).clone()
        });
        Ok(self)
    }

    /// Work since opening this tier. Server counters start at bind instead.
    pub fn tier_proofs(&self) -> Result<TierProofStatus> {
        self.tier_proofs_since(ReadCounts::default())
    }

    pub(crate) fn tier_proofs_since(&self, before: ReadCounts) -> Result<TierProofStatus> {
        let info = self.frame_index()?;
        let tier = self.tier.as_ref();
        let io = tier.map(|t| t.reads().since(before)).unwrap_or_default();
        Ok(TierProofStatus {
            store_id: info.store_id,
            head: info.head,
            through: info.through,
            mode: self.tier_read_mode(),
            shared: tier.is_some_and(Tier::shared_proofs),
            catalog_lookups: io.catalog_lookups,
            catalog_bytes: io.catalog_bytes,
            cache_lookups: io.cache_lookups,
            cache_bytes: io.cache_bytes,
            frame_reads: io.frame_reads,
            frame_bytes: io.frame_bytes,
            anchor_reads: io.anchor_reads,
            anchor_bytes: io.anchor_bytes,
            reuses: io.reuses,
            reused_bytes: io.reused_bytes,
        })
    }
}
