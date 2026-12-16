use super::*;
use crate::partition::{ExtentTransfer, Preview, WindowWork};
use crate::{TierInfo, partition::Transfer, tier::ReadCounts};

struct Publication {
    created: bool,
    rows: u64,
    bytes: u64,
    indexed: bool,
    prepared_us: u64,
}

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
    preview: Preview,
    decisions: u64,
    visible: u64,
    preview_ranges: u64,
    preview_bytes: u64,
    max_visible: u64,
    max_backlog: u64,
    edits: u64,
    planning_us: u64,
    max_planning_us: u64,
    last_visible: u64,
    last_mask: Option<u8>,
    moves: u64,
    transactions: u64,
    written: u64,
    reused: u64,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

impl Transfers {
    fn installed(&mut self, decision: WindowWork) {
        if decision.visible == 0 {
            return;
        }
        self.preview = decision.next;
        self.decisions += 1;
        self.visible = self.visible.saturating_add(decision.visible);
        self.preview_ranges = self.preview_ranges.saturating_add(decision.loaded);
        self.preview_bytes = self.preview_bytes.saturating_add(decision.bytes);
        self.max_visible = self.max_visible.max(decision.visible);
        self.max_backlog = self.max_backlog.max(decision.backlog);
        self.edits = self.edits.saturating_add(decision.edits);
        self.planning_us = self.planning_us.saturating_add(decision.micros);
        self.max_planning_us = self.max_planning_us.max(decision.micros);
        self.last_visible = decision.visible;
        self.last_mask = Some(decision.mask);
    }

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
    pub fn code_window(&self, store: &Store) -> Result<crate::CodeWindowStatus> {
        let state = store.code_placement()?;
        let w = self.counters();
        let t = &w.transfer;
        Ok(crate::CodeWindowStatus {
            store_id: state.store_id,
            head: state.head,
            mode: state.mode,
            limit: state.mode.limit(),
            external_through: state.external_through,
            external_ranges: state.external_ranges,
            decisions: t.decisions,
            visible_ranges: t.visible,
            preview_ranges: t.preview_ranges,
            preview_bytes: t.preview_bytes,
            max_visible: t.max_visible,
            max_backlog: t.max_backlog,
            edits: t.edits,
            planning_us: t.planning_us,
            max_planning_us: t.max_planning_us,
            last_visible: t.last_visible,
            last_mask: t.last_mask,
        })
    }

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
        let preview = self.counters().transfer.preview;
        let extent = db
            .reader
            .tier
            .as_ref()
            .is_some_and(|t| t.extent_width() != 0);
        if extent {
            let mut batch = ExtentTransfer::prepare(&db.reader, preview)?;
            let decisions = std::mem::take(&mut batch.work);
            let stats = Publication {
                created: batch.created(),
                rows: batch.rows,
                bytes: batch.bytes,
                indexed: true,
                prepared_us: micros(start),
            };
            self.publish(db, stats, &decisions, |s| batch.install(s))
        } else {
            let batch = Transfer::prepare_with(&db.reader, preview)?.ok_or(
                crate::Error::Corrupt("tier backlog does not match the catalog"),
            )?;
            let stats = Publication {
                created: batch.created(),
                rows: batch.rows(),
                bytes: batch.len(),
                indexed: batch.indexed(),
                prepared_us: micros(start),
            };
            self.publish(db, stats, &[batch.window_work()], |s| batch.install(s))
        }
    }

    fn publish(
        &self,
        db: &Database,
        stats: Publication,
        decisions: &[WindowWork],
        install: impl FnOnce(&mut Store) -> Result<()>,
    ) -> Result<()> {
        let Publication {
            created,
            rows,
            bytes,
            indexed,
            prepared_us: prepare,
        } = stats;
        let ranges = decisions.len() as u64;
        let mut store = db.writer()?;
        if db.stopping() {
            return Ok(());
        }
        let now = Instant::now();
        install(&mut store)?;
        let elapsed = micros(now);
        let mut w = self.counters();
        if let Some(mirror) = &mut w.mirror {
            mirror.transferred(rows);
        }
        if let Some(scrub) = &mut w.scrub {
            scrub.published();
        }
        if indexed {
            w.frames.built_ranges += ranges;
            w.frames.built_transactions += rows;
        }
        let stats = &mut w.workers;
        stats.transfers += 1;
        stats.max_transfer_ranges = stats.max_transfer_ranges.max(ranges);
        stats.max_transfer_bytes = stats.max_transfer_bytes.max(bytes);
        let t = &mut w.transfer;
        for &decision in decisions {
            t.installed(decision);
        }
        t.backlog -= ranges;
        t.moves += ranges;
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
