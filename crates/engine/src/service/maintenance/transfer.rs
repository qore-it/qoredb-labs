use super::*;
use crate::{TierInfo, partition::Transfer, tier::ReadCounts};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TierOptions {
    pub interval_ms: u64,
    pub paused: bool,
}

impl Default for TierOptions {
    fn default() -> Self {
        Self {
            interval_ms: 25,
            paused: false,
        }
    }
}

impl TierOptions {
    pub fn validate(self) -> io::Result<()> {
        if !(1..=60_000).contains(&self.interval_ms) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 1..=60000 tier interval milliseconds",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierStatus {
    #[serde(flatten)]
    pub info: TierInfo,
    pub options: Option<TierOptions>,
    pub pending: bool,
    pub moves: u64,
    pub moved_transactions: u64,
    pub written_bytes: u64,
    pub reused_bytes: u64,
    pub object_reads: u64,
    pub object_read_bytes: u64,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
}

#[derive(Default)]
pub(super) struct Transfers {
    pub(super) before: ReadCounts,
    pub(super) backlog: u64,
    moves: u64,
    transactions: u64,
    written: u64,
    reused: u64,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

impl Transfers {
    pub(super) fn new(store: &Store) -> Result<Self> {
        let Some(tier) = &store.tier else {
            return Ok(Self::default());
        };
        let info = store.tier()?;
        Ok(Self {
            before: tier.reads(),
            backlog: info.sealed_partitions - info.partitions,
            ..Self::default()
        })
    }
}

impl Maintenance {
    pub fn tier_status(&self, store: &Store) -> Result<TierStatus> {
        let info = store.tier()?;
        let work = self.counters();
        let t = &work.transfer;
        let io = store
            .tier
            .as_ref()
            .map(|d| d.reads().since(t.before))
            .unwrap_or_default();
        Ok(TierStatus {
            info,
            options: self.tier,
            pending: self.tier.is_some_and(|p| !p.paused)
                && info.partitions < info.sealed_partitions,
            moves: t.moves,
            moved_transactions: t.transactions,
            written_bytes: t.written,
            reused_bytes: t.reused,
            object_reads: io.whole_reads.saturating_add(io.frame_reads),
            object_read_bytes: io.whole_bytes.saturating_add(io.frame_bytes),
            prepare_us: t.prepare_us,
            writer_us: t.writer_us,
            max_writer_us: t.max_writer_us,
        })
    }

    pub(super) fn transfer(&self, db: &Database) -> Result<()> {
        if self.counters().frames.backlog > 0 {
            return self.backfill(db);
        }
        let start = Instant::now();
        let batch = Transfer::prepare(&db.reader)?.ok_or(crate::Error::Corrupt(
            "tier backlog does not match the catalog",
        ))?;
        let prepare = micros(start);
        let (created, rows, bytes, indexed) =
            (batch.created(), batch.rows(), batch.len(), batch.indexed());
        let mut store = db.writer()?;
        if db.stopping() {
            return Ok(());
        }
        let now = Instant::now();
        batch.install(&mut store)?;
        let elapsed = micros(now);
        let mut w = self.counters();
        if let Some(mirror) = &mut w.mirror {
            mirror.transferred(rows);
        }
        if indexed {
            w.frames.built_ranges += 1;
            w.frames.built_transactions += rows;
        }
        let t = &mut w.transfer;
        t.backlog -= 1;
        t.moves += 1;
        t.transactions += rows;
        if created {
            t.written += bytes;
        } else {
            t.reused += bytes;
        }
        t.prepare_us = t.prepare_us.saturating_add(prepare);
        t.writer_us = t.writer_us.saturating_add(elapsed);
        t.max_writer_us = t.max_writer_us.max(elapsed);
        Ok(())
    }
}
