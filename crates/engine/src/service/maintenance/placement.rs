use super::*;
use crate::PartitionInfo;
use crate::partition::{self, MAX_ROWS};

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartitionOptions {
    /// Start a range once at least this many positions are eligible.
    pub rows: usize,
    /// Protect this many newest positions from new movement.
    pub hot_rows: u64,
    pub interval_ms: u64,
}

impl Default for PartitionOptions {
    fn default() -> Self {
        Self {
            rows: 64,
            hot_rows: 128,
            interval_ms: 25,
        }
    }
}

impl PartitionOptions {
    pub fn validate(self) -> io::Result<()> {
        if !(1..=MAX_ROWS).contains(&self.rows)
            || self.hot_rows > 1_000_000
            || !(1..=60_000).contains(&self.interval_ms)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 1..=256 partition rows, 0..=1000000 hot rows and 1..=60000 interval milliseconds",
            ));
        }
        Ok(())
    }

    pub(super) fn pending(self, hot: u64) -> bool {
        hot >= self.hot_rows + self.rows as u64
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PartitionStatus {
    #[serde(flatten)]
    pub info: PartitionInfo,
    pub options: Option<PartitionOptions>,
    pub pending: bool,
    pub batches: u64,
    pub moved_transactions: u64,
    pub moved_bytes: u64,
    pub decoded_bytes: u64,
    pub max_batch_transactions: usize,
    pub max_batch_bytes: usize,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompactionStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub through: u64,
    pub enabled: bool,
    pub compact_layout: bool,
    pub batches: u64,
    pub transactions: u64,
    pub compacted: u64,
    pub preserved: u64,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackingStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub through: u64,
    pub mode: FramePacking,
    pub packed_layout: bool,
    pub batches: u64,
    pub transactions: u64,
    pub independent: u64,
    pub temporal: u64,
    pub unchanged: u64,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub saved_bytes: u64,
    pub anchor_bytes: u64,
}

#[derive(Default)]
pub(super) struct Movement {
    pub(super) packing: crate::frame::PackWork,
    pub(super) plan: crate::frame::PlanWork,
    input_bytes: u64,
    compacted: u64,
    head: u64,
    through: u64,
    pub(super) batches: u64,
    pub(super) moved_transactions: u64,
    pub(super) moved_bytes: u64,
    decoded_bytes: u64,
    max_batch_transactions: usize,
    max_batch_bytes: usize,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

impl Movement {
    pub(super) fn at(info: PartitionInfo) -> Self {
        Self {
            head: info.head,
            through: info.through,
            ..Self::default()
        }
    }

    pub(super) fn pending(&self, options: PartitionOptions) -> bool {
        options.pending(self.head - self.through)
    }
}

impl Maintenance {
    pub(crate) fn packing(&self, store: &Store) -> Result<PackingStatus> {
        let info = store.partitions()?;
        let packed_layout = store.packed_layout()?;
        let w = self.counters();
        let disabled = Movement::default();
        let m = if self.packing == FramePacking::Off {
            &disabled
        } else {
            &w.movement
        };
        let p = m.packing;
        Ok(PackingStatus {
            store_id: info.store_id,
            head: info.head,
            through: info.through,
            mode: self.packing,
            packed_layout,
            batches: m.batches,
            transactions: m.moved_transactions,
            independent: p.independent,
            temporal: p.temporal,
            unchanged: m.moved_transactions - p.independent - p.temporal,
            input_bytes: p.input_bytes,
            output_bytes: m.moved_bytes,
            saved_bytes: p.input_bytes - m.moved_bytes,
            anchor_bytes: p.anchor_bytes,
        })
    }

    pub(crate) fn compaction(&self, store: &Store) -> Result<CompactionStatus> {
        let info = store.partitions()?;
        let compact_layout = store.compact_layout()?;
        let w = self.counters();
        let disabled = Movement::default();
        let m = if self.compact { &w.movement } else { &disabled };
        Ok(CompactionStatus {
            store_id: info.store_id,
            head: info.head,
            through: info.through,
            enabled: self.compact,
            compact_layout,
            batches: m.batches,
            transactions: m.moved_transactions,
            compacted: m.compacted,
            preserved: m.moved_transactions - m.compacted,
            input_bytes: m.input_bytes,
            output_bytes: m.moved_bytes,
            saved_bytes: m.input_bytes - m.moved_bytes,
        })
    }

    pub fn observe_commit(&self, sequence: Option<u64>) {
        let (Some(options), Some(seq)) = (self.partition, sequence) else {
            return;
        };
        let mut w = self.counters();
        let old = w.movement.pending(options);
        w.movement.head = w.movement.head.max(seq);
        if !old && w.movement.pending(options) {
            self.wakeup.notify_one();
        }
    }

    pub fn partitions(&self, store: &Store) -> Result<PartitionStatus> {
        let info = store.partitions()?;
        let w = self.counters();
        let m = &w.movement;
        Ok(PartitionStatus {
            info,
            options: self.partition,
            pending: self.partition.is_some_and(|p| p.pending(info.hot_rows)),
            batches: m.batches,
            moved_transactions: m.moved_transactions,
            moved_bytes: m.moved_bytes,
            decoded_bytes: m.decoded_bytes,
            max_batch_transactions: m.max_batch_transactions,
            max_batch_bytes: m.max_batch_bytes,
            prepare_us: m.prepare_us,
            writer_us: m.writer_us,
            max_writer_us: m.max_writer_us,
        })
    }

    pub(super) fn move_range(&self, db: &Database, options: PartitionOptions) -> Result<()> {
        let start = Instant::now();
        let prepared = if self.packing == FramePacking::Adaptive {
            let hits = self.recent_hits();
            partition::Batch::prepare_observed(
                &db.reader,
                options.rows,
                options.hot_rows,
                true,
                self.packing,
                &hits,
            )?
        } else if self.packing != FramePacking::Off {
            partition::Batch::prepare_mode(
                &db.reader,
                options.rows,
                options.hot_rows,
                true,
                self.packing,
            )?
        } else if self.compact {
            partition::Batch::prepare_with(&db.reader, options.rows, options.hot_rows, true)?
        } else {
            partition::Batch::prepare(&db.reader, options.rows, options.hot_rows)?
        };
        let batch = prepared.ok_or(crate::Error::Corrupt(
            "partition trigger exceeds available tail",
        ))?;
        let prepare_us = micros(start);
        let (rows, moved, decoded) = (batch.rows(), batch.moved_bytes(), batch.decoded);
        let (input, converted) = (batch.input_bytes, batch.converted() as u64);
        let pack = batch.packing;
        let plan = batch.plan;
        let mut store = db.writer()?;
        if db.stopping() {
            return Ok(());
        }
        let start = Instant::now();
        batch.install(&mut store)?;
        let writer_us = micros(start);
        let mut w = self.counters();
        if self.tier.is_some() {
            w.transfer.backlog += 1;
        }
        let m = &mut w.movement;
        if self.packing.plans() {
            m.plan.add(plan);
        }
        m.through += rows as u64;
        m.batches += 1;
        m.moved_transactions += rows as u64;
        m.moved_bytes += moved;
        m.input_bytes = m.input_bytes.saturating_add(input);
        m.packing.input_bytes = m.packing.input_bytes.saturating_add(pack.input_bytes);
        m.packing.independent += pack.independent;
        m.packing.temporal += pack.temporal;
        m.packing.anchor_bytes = m.packing.anchor_bytes.saturating_add(pack.anchor_bytes);
        m.compacted += converted;
        m.decoded_bytes = m.decoded_bytes.saturating_add(decoded as u64);
        m.max_batch_transactions = m.max_batch_transactions.max(rows);
        m.max_batch_bytes = m.max_batch_bytes.max(decoded);
        m.prepare_us = m.prepare_us.saturating_add(prepare_us);
        m.writer_us = m.writer_us.saturating_add(writer_us);
        m.max_writer_us = m.max_writer_us.max(writer_us);
        Ok(())
    }
}
