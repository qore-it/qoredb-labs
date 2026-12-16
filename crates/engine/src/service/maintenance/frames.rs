use super::*;
use crate::{FrameIndexInfo, TierReadMode, partition::Backfill};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierReadStatus {
    #[serde(flatten)]
    pub info: FrameIndexInfo,
    pub mode: TierReadMode,
    pub pending: bool,
    pub built_ranges: u64,
    pub built_transactions: u64,
    pub backfill_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
    pub frame_reads: u64,
    pub frame_bytes: u64,
    pub whole_reads: u64,
    pub whole_bytes: u64,
}

#[derive(Default)]
pub(super) struct Progress {
    pub(super) backlog: u64,
    pub(super) built_ranges: u64,
    pub(super) built_transactions: u64,
    backfill_bytes: u64,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

impl Progress {
    pub(super) fn new(store: &Store) -> Result<Self> {
        let mut p = Self::default();
        if store.tier_read_mode() == TierReadMode::Frame {
            let index = store.frame_index()?;
            p.backlog = index.external_ranges - index.ranges;
        }
        Ok(p)
    }
}

impl Maintenance {
    pub fn tier_proofs(&self, store: &Store) -> Result<crate::TierProofStatus> {
        let before = self.counters().transfer.before;
        store.tier_proofs_since(before)
    }

    pub fn tier_reads(&self, store: &Store) -> Result<TierReadStatus> {
        let info = store.frame_index()?;
        let work = self.counters();
        let io = store
            .tier
            .as_ref()
            .map(|t| t.reads().since(work.transfer.before))
            .unwrap_or_default();
        let p = &work.frames;
        Ok(TierReadStatus {
            info,
            mode: store.tier_read_mode(),
            pending: self.tier.is_some_and(|t| !t.paused) && p.backlog > 0,
            built_ranges: p.built_ranges,
            built_transactions: p.built_transactions,
            backfill_bytes: p.backfill_bytes,
            prepare_us: p.prepare_us,
            writer_us: p.writer_us,
            max_writer_us: p.max_writer_us,
            frame_reads: io.frame_reads,
            frame_bytes: io.frame_bytes,
            whole_reads: io.whole_reads,
            whole_bytes: io.whole_bytes,
        })
    }

    pub(super) fn backfill(&self, db: &Database) -> Result<()> {
        let start = Instant::now();
        let batch = Backfill::prepare(&db.reader)?
            .ok_or(crate::Error::Corrupt("missing frame index backlog"))?;
        let prepare = micros(start);
        let (rows, bytes) = (batch.rows(), batch.bytes());
        let mut store = db.writer()?;
        if db.stopping() {
            return Ok(());
        }
        let start = Instant::now();
        batch.install(&mut store)?;
        let elapsed = micros(start);
        let mut work = self.counters();
        let p = &mut work.frames;
        p.backlog -= 1;
        p.built_ranges += 1;
        p.built_transactions += rows;
        p.backfill_bytes = p.backfill_bytes.saturating_add(bytes);
        p.prepare_us = p.prepare_us.saturating_add(prepare);
        p.writer_us = p.writer_us.saturating_add(elapsed);
        p.max_writer_us = p.max_writer_us.max(elapsed);
        Ok(())
    }
}
